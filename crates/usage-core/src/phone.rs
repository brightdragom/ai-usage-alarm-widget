//! 한도가 초기화됐다는 소식을 ntfy.sh를 거쳐 휴대폰으로 보낸다. 사용자가 켰을 때만 쓴다.
//!
//! 도구 이름이나 사용률은 보내지 않는다. 채널 이름을 아는 사람은 누구나 읽을 수 있다.

use std::time::Duration;

use crate::api;

const DEFAULT_BASE: &str = "https://ntfy.sh";
/// 서버는 3일보다 먼 예약을 거절하고, 10초보다 가까운 예약은 받지 않는다. 시계가 조금 달라도 되게 여유를 둔다.
const LATEST_SECS: i64 = 3 * 24 * 60 * 60 - 10 * 60;
const EARLIEST_SECS: i64 = 60;
/// 헷갈리는 글자(i, l, o, 0)를 뺀 32자. 휴대폰에서 직접 입력한다.
const ALPHABET: &[u8; 32] = b"abcdefghjkmnpqrstuvwxyz123456789";

pub(crate) const RESET_TEXT: &str = "AI 사용 한도가 초기화됐습니다";
pub(crate) const TEST_TEXT: &str = "시험 알림입니다. 한도가 초기화되면 이렇게 알려 드립니다";

/// 이름이 곧 비밀번호이므로 추측할 수 없게 만든다. 예: `ai-7kq2-m9xr-4tnp`
pub(crate) fn new_topic() -> Option<String> {
    let mut random = [0_u8; 12];
    getrandom::fill(&mut random).ok()?;
    let mut topic = String::from("ai");
    for (index, byte) in random.iter().enumerate() {
        if index % 4 == 0 {
            topic.push('-');
        }
        topic.push(char::from(ALPHABET[usize::from(byte % 32)]));
    }
    Some(topic)
}

pub(crate) fn is_topic(topic: &str) -> bool {
    (1..=64).contains(&topic.len())
        && topic
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

/// 서버에 미리 맡겨 둘 수 있는 시각인지.
pub(crate) fn can_schedule(at: i64, now: i64) -> bool {
    (EARLIEST_SECS..=LATEST_SECS).contains(&(at - now))
}

/// `at`이 있으면 서버가 그때까지 가지고 있다가 보낸다. 컴퓨터가 꺼져 있어도 된다.
/// **맡긴 알림은 취소할 수 없다** (2026-12-29에 ntfy.sh에서 확인). 나중에 틀린 말이 될 내용은 맡기지 않는다.
pub(crate) fn send(
    base: Option<&str>,
    topic: &str,
    text: &str,
    at: Option<i64>,
    timeout: Duration,
) -> Result<(), String> {
    let url = format!("{}/{topic}", base.unwrap_or(DEFAULT_BASE));
    let mut request = api::agent(timeout).post(url);
    if let Some(at) = at {
        request = request.header("At", at.to_string());
    }
    let response = request
        .send(text)
        .map_err(|_| "알림 서버에 연결하지 못했습니다")?;
    match response.status().as_u16() {
        200 => Ok(()),
        429 => Err("오늘 보낼 수 있는 휴대폰 알림을 다 썼습니다".to_owned()),
        status => Err(format!("알림 서버가 거절했습니다 ({status})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::tests::server;

    const TIMEOUT: Duration = Duration::from_secs(5);

    #[test]
    fn topics_are_easy_to_type_and_not_repeated() {
        let (one, other) = (new_topic().unwrap(), new_topic().unwrap());
        assert_ne!(one, other);
        assert_eq!(one.len(), "ai-7kq2-m9xr-4tnp".len());
        assert!(is_topic(&one));
        assert!(!is_topic("") && !is_topic("a/b") && !is_topic(&"a".repeat(65)));
    }

    #[test]
    fn a_time_is_sent_only_for_scheduled_messages() {
        let ok = || ("200 OK", "{}".to_owned());
        let (base, requests) = server(vec![ok(), ok()]);
        send(
            Some(&base),
            "ai-test",
            RESET_TEXT,
            Some(1_738_420_000),
            TIMEOUT,
        )
        .unwrap();
        send(Some(&base), "ai-test", TEST_TEXT, None, TIMEOUT).unwrap();
        let head = requests.recv().unwrap().to_lowercase();
        assert!(head.starts_with("post /ai-test "), "{head}");
        assert!(head.contains("\nat: 1738420000"), "{head}");
        assert!(
            head.ends_with("\n\nai 사용 한도가 초기화됐습니다"),
            "{head}"
        );
        assert!(!requests.recv().unwrap().to_lowercase().contains("\nat:"));
    }

    #[test]
    fn a_refusal_is_reported() {
        let (base, _requests) = server(vec![("429 Too Many Requests", String::new())]);
        let error = send(Some(&base), "ai-test", TEST_TEXT, None, TIMEOUT).unwrap_err();
        assert!(error.contains("다 썼습니다"), "{error}");
        assert!(send(Some("http://127.0.0.1:1"), "ai-test", "", None, TIMEOUT).is_err());
    }

    #[test]
    fn only_the_next_three_days_can_be_scheduled() {
        let day = 24 * 60 * 60;
        assert!(can_schedule(1000 + 2 * day, 1000));
        assert!(!can_schedule(1000 + 3 * day, 1000));
        assert!(!can_schedule(1010, 1000) && !can_schedule(900, 1000));
    }
}
