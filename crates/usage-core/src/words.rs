//! 알림, 메뉴, 휴대폰의 글에서 함께 쓰는 표현.

use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};

use crate::provider::Provider;
use crate::snapshot::{Reason, UsageWindow};

pub fn provider_name(id: &str) -> &str {
    match id {
        "claude-code" => "Claude Code",
        "codex" => "ChatGPT · Codex",
        "openai-api" => "OpenAI API",
        "claude-api" => "Claude API",
        other => other,
    }
}

pub fn label(window: &UsageWindow) -> String {
    let period = match window.window_minutes {
        Some(minutes) if minutes >= 24 * 60 => format!("{}일", minutes / (24 * 60)),
        Some(minutes) => format!("{}시간", minutes / 60),
        None if window.id == "monthly_budget" => "월 예산".to_owned(),
        None => "지출 한도".to_owned(),
    };
    match &window.group {
        Some(group) => format!("{group} {period}"),
        None => period,
    }
}

/// 위젯과 같은 숫자가 나오게 반올림한다. `{:.0}`은 80.5를 80으로 만든다.
pub fn percent(used: f64) -> String {
    format!("{:.0}%", used.round())
}

/// 다시 읽으려면 할 일. 화면의 버튼 이름과 맞춘다.
pub fn what_to_do(provider: &str, reason: Reason) -> &'static str {
    let is_api = Provider::from_id(provider).is_some_and(Provider::is_api);
    match reason {
        Reason::NotSignedIn if is_api => {
            "등록한 키로 비용을 볼 수 없습니다. 설정에서 키를 다시 등록해 주세요"
        }
        Reason::NotSignedIn => "로그인이 풀렸습니다. 위젯에서 '로그인'을 눌러 주세요",
        Reason::CliOutdated => {
            "공식 프로그램이 오래된 버전입니다. 위젯에서 '업데이트'를 눌러 주세요"
        }
        Reason::NotInstalled => {
            "공식 프로그램을 찾지 못했습니다. 설정에서 '설치하고 로그인'을 눌러 주세요"
        }
        Reason::PlanUnsupported => "지금 로그인한 방식으로는 사용량을 볼 수 없습니다",
        Reason::PermissionDenied => "공식 프로그램을 실행할 권한이 없습니다",
        Reason::ParseFailed => {
            "공식 프로그램의 출력이 바뀐 것 같습니다. 위젯의 새 버전이 필요할 수 있습니다"
        }
        _ => "여러 번 조회했지만 새 값을 받지 못했습니다. 위젯에 값이 보이면 지난 값입니다",
    }
}

pub fn local(at: i64, zone: TimeZone) -> Option<ZonedDateTime> {
    Some(Timestamp::from_second(at).ok()?.to_zoned_datetime(zone))
}

/// 나중에 읽어도 헷갈리지 않게 "내일" 대신 날짜를 쓴다.
pub fn full(at: &ZonedDateTime) -> String {
    format!("{}월 {}일 {}", at.month(), at.day(), clock(at))
}

pub fn clock(at: &ZonedDateTime) -> String {
    let half = if at.hour() < 12 { "오전" } else { "오후" };
    let hour = (at.hour() + 11) % 12 + 1;
    match at.minute() {
        0 => format!("{half} {hour}시"),
        minute => format!("{half} {hour}시 {minute}분"),
    }
}

pub fn time(at: i64, zone: TimeZone) -> Option<String> {
    local(at, zone).map(|at| full(&at))
}
