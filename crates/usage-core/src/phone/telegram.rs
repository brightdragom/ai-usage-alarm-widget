//! 텔레그램 봇으로 알린다. 사용자가 직접 만들어 토큰을 입력한 봇만 쓴다.
//!
//! 봇은 메시지를 예약할 수 없다(<https://core.telegram.org/method/messages.sendMessage>, 2026-12-30 확인).
//! 그래서 초기화된 것을 앱이 확인한 뒤에 보낸다.

use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::api;
use crate::secret::ApiKey;

/// 보안 저장소에 두는 이름. 토큰과 대화 번호를 `토큰/번호`로 함께 둔다. 번호는 사용자의 계정 ID다.
pub const SECRET: &str = "telegram";

const DEFAULT_BASE: &str = "https://api.telegram.org";
const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
/// 새 메시지가 없으면 서버가 이만큼 기다렸다가 답한다.
const LONG_POLL_SECS: &str = "2";
const HELLO_TEXT: &str = "AI Usage Widget과 연결했습니다. 한도가 초기화되면 여기로 알려 드립니다";

/// 토큰을 확인한 봇.
#[derive(Debug)]
pub struct Bot {
    /// `@` 없는 아이디.
    pub name: String,
    /// 봇에게 말을 건 사람이 있으면 보안 저장소에 둘 값. 없으면 아직 연결할 수 없다.
    pub secret: Option<ApiKey>,
}

#[derive(Deserialize)]
struct Response<T> {
    result: T,
}

#[derive(Deserialize)]
struct Me {
    username: Option<String>,
}

#[derive(Deserialize)]
struct Update {
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    from: Option<Sender>,
    chat: Chat,
}

#[derive(Deserialize)]
struct Sender {
    is_bot: bool,
}

#[derive(Deserialize)]
struct Chat {
    id: i64,
    #[serde(rename = "type")]
    kind: String,
}

/// 메시지를 통째로 붙여 넣어도 되게 토큰처럼 생긴 부분만 고른다. 예: `123456:ABC-DEF…`
fn token(text: &str) -> Option<&str> {
    text.split_whitespace().find(|word| {
        word.split_once(':').is_some_and(|(id, key)| {
            !id.is_empty()
                && id.bytes().all(|byte| byte.is_ascii_digit())
                && key.len() >= 30
                && key
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
        })
    })
}

pub(crate) fn is_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// 브라우저에서 열면 텔레그램의 그 대화로 이어지는 주소.
pub fn link(name: &str) -> Option<String> {
    is_name(name).then(|| format!("https://t.me/{name}"))
}

/// 토큰을 확인하고, 봇에게 말을 건 사람이 있으면 인사를 보낸다.
///
/// 새로 만든 봇의 아이디는 만든 사람만 안다. 다른 사람이 먼저 말을 걸었더라도 사용자가 나중에 걸면 그쪽을 고른다.
/// 받은 메시지를 읽었다고 표시하지 않으므로(`offset`) 되풀이해 불러도 된다.
pub(crate) fn connect(base: Option<&str>, text: &str, timeout: Duration) -> Result<Bot, String> {
    let token = token(text).ok_or(
        "토큰이 아닙니다. BotFather가 보낸 메시지에서 숫자로 시작하는 토큰을 복사해 주세요",
    )?;
    let me: Me = call(base, token, "getMe", &[], timeout)?;
    let name = me
        .username
        .filter(|name| is_name(name))
        .ok_or("봇의 아이디를 읽지 못했습니다")?;
    let wait = [("timeout", LONG_POLL_SECS)];
    let updates: Vec<Update> = call(base, token, "getUpdates", &wait, timeout)?;
    let chat = updates
        .into_iter()
        .rev()
        .filter_map(|update| update.message)
        .find(|message| {
            message.chat.kind == "private" && !message.from.as_ref().is_some_and(|from| from.is_bot)
        })
        .map(|message| message.chat.id);
    let secret = chat.and_then(|chat| ApiKey::parse(&format!("{token}/{chat}")));
    if let Some(secret) = &secret {
        send(base, secret, HELLO_TEXT, timeout)?;
    }
    Ok(Bot { name, secret })
}

pub(crate) fn send(
    base: Option<&str>,
    secret: &ApiKey,
    text: &str,
    timeout: Duration,
) -> Result<(), String> {
    let (token, chat) = secret
        .expose()
        .split_once('/')
        .ok_or("저장한 토큰이 깨졌습니다. 연결을 해제하고 다시 연결해 주세요")?;
    let message = [("chat_id", chat), ("text", text)];
    call::<serde::de::IgnoredAny>(base, token, "sendMessage", &message, timeout).map(|_| ())
}

/// 주소에 토큰이 들어 있으므로 연결 오류의 내용은 보여주지도 남기지도 않는다.
fn call<T: DeserializeOwned>(
    base: Option<&str>,
    token: &str,
    method: &str,
    fields: &[(&str, &str)],
    timeout: Duration,
) -> Result<T, String> {
    let url = format!("{}/bot{token}/{method}", base.unwrap_or(DEFAULT_BASE));
    let mut response = api::agent(timeout)
        .post(url)
        .send_form(fields.iter().copied())
        .map_err(|_| "텔레그램에 연결하지 못했습니다")?;
    match response.status().as_u16() {
        200 => {}
        401 | 404 => return Err("토큰이 맞지 않습니다. BotFather에서 확인해 주세요".into()),
        403 => {
            return Err("봇이 차단되어 있습니다. 텔레그램에서 봇의 차단을 해제해 주세요".into());
        }
        409 => return Err("다른 프로그램이 쓰는 봇입니다. 새 봇을 만들어 주세요".into()),
        429 => return Err("텔레그램에 너무 자주 요청했습니다. 잠시 뒤에 다시 해 주세요".into()),
        status => return Err(format!("텔레그램이 거절했습니다 ({status})")),
    }
    let body = response.body_mut().with_config().limit(MAX_BODY_BYTES);
    body.read_to_string()
        .ok()
        .and_then(|body| serde_json::from_str::<Response<T>>(&body).ok())
        .map(|response| response.result)
        .ok_or_else(|| "텔레그램의 응답을 이해하지 못했습니다".into())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::api::tests::server;

    const TIMEOUT: Duration = Duration::from_secs(5);
    pub(crate) const TOKEN: &str = "123456:test-token_test-token_test-token";
    const ME: &str = r#"{"ok":true,"result":{"id":123456,"is_bot":true,"first_name":"내 봇","username":"my_usage_bot"}}"#;

    fn ok(body: &str) -> (&'static str, String) {
        ("200 OK", body.to_owned())
    }

    fn message(id: i64, kind: &str, is_bot: bool) -> String {
        format!(
            r#"{{"update_id":1,"message":{{"message_id":1,"from":{{"id":{id},"is_bot":{is_bot},"first_name":"이름"}},"chat":{{"id":{id},"type":"{kind}"}},"date":1,"text":"/start"}}}}"#
        )
    }

    #[test]
    fn the_token_is_found_in_the_whole_message() {
        let text = format!("Use this token to access the HTTP API:\n{TOKEN}\nKeep it secure");
        assert_eq!(token(&text), Some(TOKEN));
        for bad in [
            "",
            "API:",
            "123456:short",
            "ab:test-token_test-token_test-token",
        ] {
            assert_eq!(token(bad), None, "{bad}");
        }
        let slash = format!("{TOKEN}/../getMe");
        assert_eq!(token(&slash), None);
        assert_eq!(link("BotFather").as_deref(), Some("https://t.me/BotFather"));
        assert_eq!(link("a/../b"), None);
    }

    #[test]
    fn waits_until_someone_talks_to_the_bot() {
        let group = message(-5, "group", false);
        let other = r#"{"update_id":2,"my_chat_member":{}}"#;
        let updates = format!(r#"{{"ok":true,"result":[{group},{other}]}}"#);
        let (base, requests) = server(vec![ok(ME), ok(&updates)]);
        let bot = connect(Some(&base), TOKEN, TIMEOUT).unwrap();
        assert_eq!(bot.name, "my_usage_bot");
        assert!(bot.secret.is_none());
        let first = requests.recv().unwrap();
        assert!(
            first.starts_with(&format!("POST /bot{TOKEN}/getMe ")),
            "{first}"
        );
        let second = requests.recv().unwrap();
        assert!(
            second.starts_with(&format!("POST /bot{TOKEN}/getUpdates ")),
            "{second}"
        );
        assert!(!second.contains("offset"), "{second}");
        assert!(requests.try_recv().is_err());
    }

    #[test]
    fn greets_the_last_person_and_can_send_again() {
        let (stranger, bot, user) = (
            message(7, "private", false),
            message(8, "private", true),
            message(42, "private", false),
        );
        let updates = format!(r#"{{"ok":true,"result":[{stranger},{user},{bot}]}}"#);
        let sent = ok(r#"{"ok":true,"result":{"message_id":2}}"#);
        let (base, requests) = server(vec![ok(ME), ok(&updates), sent.clone(), sent]);
        let secret = connect(Some(&base), TOKEN, TIMEOUT)
            .unwrap()
            .secret
            .unwrap();
        assert_eq!(secret.expose(), format!("{TOKEN}/42"));
        send(Some(&base), &secret, super::super::RESET_TEXT, TIMEOUT).unwrap();
        let requests: Vec<_> = (0..4).map(|_| requests.recv().unwrap()).collect();
        for request in &requests[2..] {
            assert!(
                request.starts_with(&format!("POST /bot{TOKEN}/sendMessage ")),
                "{request}"
            );
            assert!(request.contains("\n\nchat_id=42&text=AI"), "{request}");
        }
    }

    #[test]
    fn a_refusal_says_what_to_do_without_the_token() {
        for (status, expected) in [
            ("401 Unauthorized", "토큰이 맞지 않습니다"),
            ("403 Forbidden", "차단"),
            ("409 Conflict", "다른 프로그램"),
            ("500 Internal Server Error", "(500)"),
            ("200 OK", "이해하지 못했습니다"),
        ] {
            let (base, _requests) = server(vec![(status, "{}".to_owned())]);
            let error = connect(Some(&base), TOKEN, TIMEOUT).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
        let error = connect(Some("http://127.0.0.1:1"), TOKEN, TIMEOUT).unwrap_err();
        assert!(
            error.contains("연결하지 못했습니다") && !error.contains("test-token"),
            "{error}"
        );
        assert!(
            connect(None, "토큰", TIMEOUT)
                .unwrap_err()
                .contains("토큰이 아닙니다")
        );
    }

    /// 실제 서버에 가짜 토큰을 보내 주소와 TLS를 확인한다. `cargo test -p usage-core -- --ignored`
    #[test]
    #[ignore = "네트워크가 필요하다"]
    fn the_real_server_rejects_a_fake_token() {
        let error = connect(None, TOKEN, Duration::from_secs(20)).unwrap_err();
        assert!(error.contains("토큰이 맞지 않습니다"), "{error}");
    }
}
