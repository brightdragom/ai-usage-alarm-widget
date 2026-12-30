//! 텔레그램 봇으로 알린다. 사용자가 직접 만들어 토큰을 입력한 봇만 쓴다.
//!
//! 봇은 메시지를 예약할 수 없다(<https://core.telegram.org/method/messages.sendMessage>, 2026-12-30 확인).
//! 그래서 초기화된 것을 앱이 확인한 뒤에 보낸다.
//!
//! 봇에게 온 메시지는 한 프로그램만 받을 수 있다. 같은 봇을 다른 컴퓨터에서도 연결하면 나중에 기다린 쪽이 받고,
//! 먼저 기다리던 쪽은 409로 끊긴다(<https://github.com/tdlib/telegram-bot-api>의 `abort_long_poll`, 2026-12-31 확인).

use std::time::Duration;

use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};

use crate::api;
use crate::collect::unix_now;
use crate::log;
use crate::secret::ApiKey;

/// 보안 저장소에 두는 이름. 토큰과 대화 번호를 `토큰/번호`로 함께 둔다. 번호는 사용자의 계정 ID다.
pub const SECRET: &str = "telegram";

const DEFAULT_BASE: &str = "https://api.telegram.org";
const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
/// 새 메시지가 없으면 서버가 이만큼 기다렸다가 답한다.
const LONG_POLL_SECS: &str = "2";
const HELLO_TEXT: &str = "AI Usage Widget과 연결했습니다. 한도가 초기화되면 여기로 알려 드립니다. /usage를 보내면 지금 사용량을 답합니다";
/// 질문을 기다릴 때 한 번에 이만큼 기다린다. 연결을 해제해도 이만큼은 요청이 남아 있을 수 있다.
const LISTEN_SECS: u64 = 25;
/// 이만큼 지난 질문에는 답하지 않는다. 절전에서 깨어난 뒤 몇 시간 전의 질문에 답하면 뜬금없다.
const OLD_QUESTION_SECS: i64 = 10 * 60;
/// 연결할 때 화면에 보여주고 대화에서 확인하는 번호의 길이.
const CODE_LENGTH: usize = 6;
/// 봇과의 대화에서 메뉴로 보이는 명령.
const COMMANDS: &str = r#"[{"command":"usage","description":"지금 사용량 보기"},{"command":"refresh","description":"새로 조회해서 보기"}]"#;

/// 토큰을 확인한 봇.
#[derive(Debug)]
pub struct Bot {
    /// `@` 없는 아이디.
    pub name: String,
    /// 화면의 번호를 보낸 사람이 있으면 보안 저장소에 둘 값. 없으면 아직 연결할 수 없다.
    pub secret: Option<ApiKey>,
}

#[derive(Deserialize)]
struct Response<T> {
    ok: bool,
    result: T,
}

#[derive(Deserialize)]
struct Me {
    username: Option<String>,
}

#[derive(Deserialize)]
struct Update {
    update_id: i64,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    from: Option<Sender>,
    chat: Chat,
    date: i64,
    text: Option<String>,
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

fn is_code(code: &str) -> bool {
    code.len() == CODE_LENGTH && code.bytes().all(|byte| byte.is_ascii_digit())
}

/// 브라우저에서 열면 텔레그램의 그 대화로 이어지는 주소.
/// `code`가 있으면 **시작**을 누를 때 봇에게 `/start 번호`가 간다(<https://core.telegram.org/bots/features#deep-linking>).
pub fn link(name: &str, code: Option<&str>) -> Option<String> {
    let link = is_name(name).then(|| format!("https://t.me/{name}"))?;
    match code {
        Some(code) => is_code(code).then(|| format!("{link}?start={code}")),
        None => Some(link),
    }
}

/// 토큰을 확인하고, 화면의 번호를 보낸 사람이 있으면 그 대화에 인사를 보낸다.
///
/// 봇의 아이디를 아는 사람은 누구나 말을 걸 수 있다. 번호를 확인하지 않으면 남의 대화에 사용량을 답하게 된다.
/// 받은 메시지를 읽었다고 표시하지 않으므로(`offset`) 되풀이해 불러도 된다.
pub(crate) fn connect(
    base: Option<&str>,
    text: &str,
    code: &str,
    timeout: Duration,
) -> Result<Bot, String> {
    if !is_code(code) {
        return Err("연결 번호가 잘못됐습니다. 다시 눌러 주세요".into());
    }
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
            let text = message.text.as_deref().unwrap_or_default();
            message.chat.kind == "private"
                && !message.from.as_ref().is_some_and(|from| from.is_bot)
                && text.split_whitespace().any(|word| word == code)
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
    let (token, chat) = split(secret)?;
    let message = [("chat_id", chat), ("text", text)];
    call::<IgnoredAny>(base, token, "sendMessage", &message, timeout).map(|_| ())
}

/// 사용자가 봇에게 물은 것.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Question {
    Usage,
    Refresh,
    /// 모르는 말이면 쓸 수 있는 명령을 알려준다.
    Help,
}

impl Question {
    fn new(text: &str) -> Self {
        let word = text.split_whitespace().next().unwrap_or_default();
        // 그룹에서 고른 명령에는 `/usage@my_usage_bot`처럼 봇의 아이디가 붙는다.
        let word = word.split('@').next().unwrap_or_default();
        match word.to_ascii_lowercase().as_str() {
            "/usage" | "사용량" => Self::Usage,
            "/refresh" | "새로고침" => Self::Refresh,
            _ => Self::Help,
        }
    }
}

/// 연결한 대화에서 온 질문을 기다린다. 다른 사람이 봇에게 건 말은 버린다.
pub(crate) struct Listener {
    base: Option<String>,
    secret: ApiKey,
    /// 다음에 받을 메시지의 번호. 아직 한 번도 받지 않았으면 `None`.
    offset: Option<i64>,
}

impl Listener {
    pub fn new(base: Option<String>, secret: ApiKey) -> Self {
        Self {
            base,
            secret,
            offset: None,
        }
    }

    /// 질문이 오거나 `LISTEN_SECS`가 지날 때까지 기다린다. 여러 개가 와 있으면 마지막 것만 돌려준다.
    pub fn wait(&mut self, timeout: Duration) -> Result<Option<Question>, String> {
        let base = self.base.as_deref();
        let (token, chat) = split(&self.secret)?;
        let Some(offset) = self.offset else {
            // 꺼져 있던 동안 온 질문에 이제 답하면 뜬금없다. 마지막 것까지 받은 것으로 치고 버린다.
            let last: Vec<Update> = call(base, token, "getUpdates", &[("offset", "-1")], timeout)?;
            self.offset = Some(last.last().map_or(0, |update| update.update_id + 1));
            let scope = format!(r#"{{"type":"chat","chat_id":{chat}}}"#);
            let commands = [("commands", COMMANDS), ("scope", &scope)];
            // 메뉴가 없어도 직접 입력하면 된다.
            let _ = call::<IgnoredAny>(base, token, "setMyCommands", &commands, timeout);
            return Ok(None);
        };
        let fields = [
            ("offset", &*offset.to_string()),
            ("timeout", &*LISTEN_SECS.to_string()),
            ("allowed_updates", r#"["message"]"#),
        ];
        let timeout = timeout + Duration::from_secs(LISTEN_SECS);
        let updates: Vec<Update> = call(base, token, "getUpdates", &fields, timeout)?;
        let mut question = None;
        for update in updates {
            // 일주일 넘게 메시지가 없으면 다음 번호는 아무 수나 된다. 더 작아져도 그대로 따른다.
            self.offset = Some(update.update_id + 1);
            if let Some(message) = update.message
                && message.chat.kind == "private"
                && message.chat.id.to_string() == chat
            {
                if unix_now() - message.date > OLD_QUESTION_SECS {
                    log::write("텔레그램 질문이 오래되어 답하지 않음");
                    continue;
                }
                question = Some(Question::new(&message.text.unwrap_or_default()));
            }
        }
        Ok(question)
    }

    pub fn answer(&self, text: &str, timeout: Duration) -> Result<(), String> {
        send(self.base.as_deref(), &self.secret, text, timeout)
    }

    /// 답이 늦어질 때 "입력 중"으로 보이게 한다. 5초쯤 지나면 사라진다.
    pub fn show_typing(&self, timeout: Duration) {
        if let Ok((token, chat)) = split(&self.secret) {
            let fields = [("chat_id", chat), ("action", "typing")];
            let base = self.base.as_deref();
            let _ = call::<IgnoredAny>(base, token, "sendChatAction", &fields, timeout);
        }
    }
}

/// 토큰과 대화 번호.
fn split(secret: &ApiKey) -> Result<(&str, &str), &'static str> {
    secret
        .expose()
        .split_once('/')
        .ok_or("저장한 토큰이 깨졌습니다. 연결을 해제하고 다시 연결해 주세요")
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
        409 => return Err("다른 컴퓨터나 프로그램이 쓰는 봇입니다. 새 봇을 만들어 주세요".into()),
        429 => return Err("텔레그램에 너무 자주 요청했습니다. 잠시 뒤에 다시 해 주세요".into()),
        status => return Err(format!("텔레그램이 거절했습니다 ({status})")),
    }
    let body = response.body_mut().with_config().limit(MAX_BODY_BYTES);
    body.read_to_string()
        .ok()
        .and_then(|body| serde_json::from_str::<Response<T>>(&body).ok())
        .filter(|response| response.ok)
        .map(|response| response.result)
        .ok_or_else(|| "텔레그램의 응답을 이해하지 못했습니다".into())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::mpsc::{self, Receiver};
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::api::tests::{serve, server};

    const TIMEOUT: Duration = Duration::from_secs(5);
    pub(crate) const TOKEN: &str = "123456:test-token_test-token_test-token";
    const ME: &str = r#"{"ok":true,"result":{"id":123456,"is_bot":true,"first_name":"내 봇","username":"my_usage_bot"}}"#;

    fn ok(body: &str) -> (&'static str, String) {
        ("200 OK", body.to_owned())
    }

    /// 번호가 `{n}`인 메시지. 받는 서버가 번호를 채운다.
    pub(crate) fn message(id: i64, kind: &str, text: &str) -> String {
        let is_bot = id == BOT;
        format!(
            r#"{{"update_id":{{n}},"message":{{"message_id":1,"from":{{"id":{id},"is_bot":{is_bot},"first_name":"이름"}},"chat":{{"id":{id},"type":"{kind}"}},"date":{},"text":"{text}"}}}}"#,
            unix_now()
        )
    }

    const BOT: i64 = 8;

    const CODE: &str = "048213";

    fn started(id: i64, kind: &str) -> String {
        message(id, kind, &format!("/start {CODE}")).replace("{n}", "1")
    }

    /// 봇 서버를 흉내 낸다. `asked`에 넣은 메시지를 봇에게 주고, 봇이 보낸 것만 돌려준다.
    /// 보낸 것에는 `statuses`의 차례대로 답한다.
    pub(crate) fn bot(
        statuses: Vec<&'static str>,
        asked: Arc<Mutex<Vec<String>>>,
    ) -> (String, Receiver<String>) {
        let mut statuses = statuses.into_iter();
        let (sender, requests) = mpsc::channel();
        let mut number = 0;
        let base = serve(move |request| {
            if request.contains("/getUpdates ") {
                let messages = std::mem::take(&mut *asked.lock().unwrap());
                let numbered = messages.iter().map(|message| {
                    number += 1;
                    message.replace("{n}", &number.to_string())
                });
                let updates = numbered.collect::<Vec<_>>().join(",");
                return Some(ok(&format!(r#"{{"ok":true,"result":[{updates}]}}"#)));
            }
            if !request.contains("/setMyCommands ") {
                sender.send(decoded(&request)).unwrap();
                let body = r#"{"ok":true,"result":{}}"#.to_owned();
                return Some((statuses.next()?, body));
            }
            Some(ok(r#"{"ok":true,"result":true}"#))
        });
        (base, requests)
    }

    fn decoded(form: &str) -> String {
        let mut bytes = Vec::new();
        let mut rest = form.as_bytes();
        while let Some((first, after)) = rest.split_first() {
            let hex = after.get(..2).and_then(|hex| std::str::from_utf8(hex).ok());
            let byte = hex.and_then(|hex| u8::from_str_radix(hex, 16).ok());
            if let (b'%', Some(byte)) = (first, byte) {
                bytes.push(byte);
                rest = &after[2..];
            } else {
                bytes.push(if *first == b'+' { b' ' } else { *first });
                rest = after;
            }
        }
        String::from_utf8(bytes).unwrap()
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
        let bot_father = link("BotFather", None);
        assert_eq!(bot_father.as_deref(), Some("https://t.me/BotFather"));
        let mine = link("my_bot", Some(CODE));
        assert_eq!(mine.as_deref(), Some("https://t.me/my_bot?start=048213"));
        assert_eq!(link("a/../b", None), None);
        assert_eq!(link("my_bot", Some("1&b=2")), None);
    }

    #[test]
    fn waits_until_someone_talks_to_the_bot() {
        let group = started(-5, "group");
        let other = r#"{"update_id":2,"my_chat_member":{}}"#;
        // 번호를 모르는 사람이 말을 걸었다.
        let stranger = message(7, "private", "/start 111111").replace("{n}", "3");
        let updates = format!(r#"{{"ok":true,"result":[{group},{other},{stranger}]}}"#);
        let (base, requests) = server(vec![ok(ME), ok(&updates)]);
        let bot = connect(Some(&base), TOKEN, CODE, TIMEOUT).unwrap();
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
    fn greets_who_sent_the_code_and_can_send_again() {
        let stranger = |text| message(7, "private", text).replace("{n}", "1");
        let (user, bot) = (started(42, "private"), started(BOT, "private"));
        let (early, late) = (stranger("/start"), stranger("/usage"));
        let updates = format!(r#"{{"ok":true,"result":[{early},{user},{bot},{late}]}}"#);
        let sent = ok(r#"{"ok":true,"result":{"message_id":2}}"#);
        let (base, requests) = server(vec![ok(ME), ok(&updates), sent.clone(), sent]);
        let secret = connect(Some(&base), TOKEN, CODE, TIMEOUT)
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
    fn only_the_last_new_question_from_the_connected_chat_counts() {
        let updates = |messages: &[(i64, String)]| {
            let numbered = messages
                .iter()
                .map(|(number, message)| message.replace("{n}", &number.to_string()));
            let updates = numbered.collect::<Vec<_>>().join(",");
            ok(&format!(r#"{{"ok":true,"result":[{updates}]}}"#))
        };
        let from = |id, text| message(id, "private", text);
        let (base, requests) = server(vec![
            // 꺼져 있던 동안 온 질문.
            updates(&[(10, from(42, "/usage"))]),
            ok(r#"{"ok":true,"result":true}"#),
            updates(&[
                (11, from(42, "/usage")),
                (12, message(42, "group", "/refresh")),
                (13, from(7, "/refresh")),
            ]),
            // 절전하는 동안 온 질문.
            updates(&[
                (
                    13,
                    from(42, "/usage").replace(r#""date":"#, r#""date":1,"was":"#),
                ),
                (14, from(7, "/usage")),
            ]),
            updates(&[(15, from(42, "/refresh")), (16, from(42, "안녕"))]),
            // 일주일 넘게 메시지가 없으면 번호가 더 작아질 수 있다.
            updates(&[(3, from(42, "/refresh"))]),
            updates(&[]),
        ]);
        let secret = ApiKey::parse(&format!("{TOKEN}/42")).unwrap();
        let mut listener = Listener::new(Some(base), secret);
        let mut wait = || listener.wait(TIMEOUT).unwrap();
        assert_eq!(wait(), None);
        assert_eq!(wait(), Some(Question::Usage));
        assert_eq!(wait(), None);
        assert_eq!(wait(), Some(Question::Help));
        assert_eq!(wait(), Some(Question::Refresh));
        assert_eq!(wait(), None);

        let sent: Vec<_> = requests
            .iter()
            .take(7)
            .map(|request| decoded(request.split_once("\n\n").unwrap().1))
            .collect();
        assert_eq!(sent[0], "offset=-1");
        assert!(sent[1].ends_with(r#"&scope={"type":"chat","chat_id":42}"#));
        let commands = sent[1].split('&').next().unwrap();
        let commands = commands.strip_prefix("commands=").unwrap();
        let commands: Vec<serde_json::Value> = serde_json::from_str(commands).unwrap();
        for command in &commands {
            let text = format!("/{}@my_usage_bot", command["command"].as_str().unwrap());
            assert_ne!(Question::new(&text), Question::Help, "{text}");
        }
        for (request, offset) in sent[2..].iter().zip([11, 14, 15, 17, 4]) {
            let expected = format!(r#"offset={offset}&timeout=25&allowed_updates=["message"]"#);
            assert_eq!(*request, expected);
        }
        assert_eq!(Question::new("사용량 알려줘"), Question::Usage);
        assert_eq!(Question::new(""), Question::Help);
    }

    #[test]
    fn a_refusal_says_what_to_do_without_the_token() {
        for (status, expected) in [
            ("401 Unauthorized", "토큰이 맞지 않습니다"),
            ("403 Forbidden", "차단"),
            ("409 Conflict", "프로그램이 쓰는 봇"),
            ("500 Internal Server Error", "(500)"),
            ("200 OK", "이해하지 못했습니다"),
        ] {
            let (base, _requests) = server(vec![(status, "{}".to_owned())]);
            let error = connect(Some(&base), TOKEN, CODE, TIMEOUT).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
        let error = connect(Some("http://127.0.0.1:1"), TOKEN, CODE, TIMEOUT).unwrap_err();
        assert!(
            error.contains("연결하지 못했습니다") && !error.contains("test-token"),
            "{error}"
        );
        assert!(
            connect(None, "토큰", CODE, TIMEOUT)
                .unwrap_err()
                .contains("토큰이 아닙니다")
        );
        for code in ["", "12345", "12345a", "1234567"] {
            let error = connect(None, TOKEN, code, TIMEOUT).unwrap_err();
            assert!(error.contains("연결 번호"), "{error}");
        }
    }

    #[test]
    fn a_refusal_in_the_body_is_not_taken_as_sent() {
        let (base, _requests) = server(vec![ok(r#"{"ok":false,"result":null}"#)]);
        let secret = ApiKey::parse(&format!("{TOKEN}/42")).unwrap();
        assert!(send(Some(&base), &secret, "글", TIMEOUT).is_err());
    }

    /// 실제 서버에 가짜 토큰을 보내 주소와 TLS를 확인한다. `cargo test -p usage-core -- --ignored`
    #[test]
    #[ignore = "네트워크가 필요하다"]
    fn the_real_server_rejects_a_fake_token() {
        let error = connect(None, TOKEN, CODE, Duration::from_secs(20)).unwrap_err();
        assert!(error.contains("토큰이 맞지 않습니다"), "{error}");
    }
}
