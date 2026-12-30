//! 알림의 문구를 만들고 화면에 띄운다. 무엇을 언제 알릴지는 `usage-core`가 정한다.

use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;

use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};
use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;
use usage_core::{Alert, AlertKind, PhoneStatus, Provider, Reason, SentAlert, log};

use crate::tray::{label, provider_name};

/// 앱을 설치하고 처음 보내는 알림 두 개가 겹치면 Windows가 하나를 버릴 때가 있다(2026-12-30 확인).
/// 플러그인은 다 보냈는지 알려 주지 않으므로 넉넉히 띄운다.
const GAP: Duration = Duration::from_secs(1);

/// 설정 화면에 보여줄 지난 알림. `contracts/examples/recent-alerts.json`과 형식이 같아야 한다.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShownAlert {
    at: i64,
    title: String,
    body: String,
    reset_at: Option<i64>,
    phone: Option<PhoneStatus>,
}

impl From<SentAlert> for ShownAlert {
    fn from(SentAlert { at, alert, phone }: SentAlert) -> Self {
        let (title, body) = text(&alert, TimeZone::system());
        let reset_at = match alert.kind {
            AlertKind::Reset { at, .. } => at,
            _ => None,
        };
        Self {
            at,
            title,
            body,
            reset_at,
            phone,
        }
    }
}

/// 받은 알림을 하나씩 차례로 띄운다.
pub fn start(app: AppHandle) -> Sender<Alert> {
    let (sender, alerts) = mpsc::channel();
    thread::spawn(move || {
        for alert in alerts {
            show(&app, &alert);
            thread::sleep(GAP);
        }
    });
    sender
}

fn show(app: &AppHandle, alert: &Alert) {
    let (title, body) = text(alert, TimeZone::system());
    let result = app.notification().builder().title(title).body(body).show();
    if let Err(error) = result {
        log::write(format_args!("알림을 보내지 못함: {error}"));
    }
}

fn text(alert: &Alert, zone: TimeZone) -> (String, String) {
    let name = provider_name(&alert.provider);
    let window = alert.window.as_ref();
    let used = window.and_then(|w| w.used_percent).unwrap_or_default();
    let label = window.map(label).unwrap_or_default();
    let resets_at = window.and_then(|window| local(window.resets_at?, zone.clone()));
    let reset = resets_at
        .as_ref()
        .map(|at| format!("{}에 초기화", full(at)));
    match alert.kind {
        AlertKind::Over(_) => {
            let basis = format!("기준: {label}");
            (
                format!("{name} 사용률 {used:.0}%"),
                reset.map_or(basis.clone(), |reset| format!("{basis} · {reset}")),
            )
        }
        AlertKind::RunsOut { at } => {
            let used = format!("사용 {used:.0}%");
            let body = local(at, zone).zip(resets_at).map(|(at, reset)| {
                let same_day = at.date() == reset.date();
                let reset = if same_day {
                    clock(&reset)
                } else {
                    full(&reset)
                };
                format!("이 속도면 {}쯤 소진 · {reset}에 초기화 · {used}", full(&at))
            });
            (
                format!("{name} {label} 한도가 모자랄 것 같습니다"),
                body.unwrap_or(used),
            )
        }
        AlertKind::Stopped(reason) => (
            format!("{name} 사용량을 읽지 못하고 있습니다"),
            what_to_do(&alert.provider, reason).to_owned(),
        ),
        AlertKind::Reset { before, .. } => (
            format!("{name} 한도가 초기화됐습니다"),
            format!("{label} 한도 · 사용 {before}% → {used:.0}%"),
        ),
        AlertKind::ResetsSoon => {
            let left = format!("{:.0}% 남음", 100.0 - used);
            (
                format!("{name} {label} 한도가 하루 안에 초기화됩니다"),
                reset.map_or(left.clone(), |reset| format!("{reset} · {left}")),
            )
        }
    }
}

/// 다시 읽으려면 할 일. 화면의 버튼 이름과 맞춘다.
fn what_to_do(provider: &str, reason: Reason) -> &'static str {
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

fn local(at: i64, zone: TimeZone) -> Option<ZonedDateTime> {
    Some(Timestamp::from_second(at).ok()?.to_zoned_datetime(zone))
}

/// 나중에 읽어도 헷갈리지 않게 "내일" 대신 날짜를 쓴다.
fn full(at: &ZonedDateTime) -> String {
    format!("{}월 {}일 {}", at.month(), at.day(), clock(at))
}

fn clock(at: &ZonedDateTime) -> String {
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

#[cfg(test)]
mod tests {
    use usage_core::UsageWindow;

    use super::*;

    fn sample(minutes: u32, used: f64, resets_at: Option<i64>, kind: AlertKind) -> Alert {
        Alert {
            provider: "codex".into(),
            window: Some(UsageWindow {
                id: "primary".into(),
                group: None,
                window_minutes: Some(minutes),
                used_percent: Some(used),
                resets_at,
                disabled: false,
            }),
            kind,
        }
    }

    fn alert(minutes: u32, used: f64, resets_at: Option<i64>, kind: AlertKind) -> (String, String) {
        let alert = sample(minutes, used, resets_at, kind);
        text(&alert, TimeZone::fixed(jiff::tz::offset(9)))
    }

    #[test]
    fn past_alerts_match_the_contract_example() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../contracts/examples/recent-alerts.json"
        );
        let example: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let reset = AlertKind::Reset {
            before: 84,
            at: Some(1_738_416_600),
        };
        let sent = SentAlert {
            at: 1_738_416_960,
            alert: sample(300, 2.0, None, reset),
            phone: Some(PhoneStatus::Sent),
        };
        let shown = serde_json::to_value(ShownAlert::from(sent)).unwrap();
        assert_eq!(shown, example[0]);
    }

    #[test]
    fn says_which_limit_and_how_much_is_used() {
        let (title, body) = alert(300, 84.2, None, AlertKind::Over(80));
        assert_eq!(title, "ChatGPT · Codex 사용률 84%");
        assert_eq!(body, "기준: 5시간");
        let (_, body) = alert(300, 84.2, Some(1_738_420_000), AlertKind::Over(80));
        assert_eq!(body, "기준: 5시간 · 2월 1일 오후 11시 26분에 초기화");

        let reset = AlertKind::Reset {
            before: 84,
            at: None,
        };
        let (title, body) = alert(300, 2.0, None, reset);
        assert_eq!(title, "ChatGPT · Codex 한도가 초기화됐습니다");
        assert_eq!(body, "5시간 한도 · 사용 84% → 2%");
    }

    #[test]
    fn says_when_the_limit_runs_out_and_resets() {
        // 2025-02-01 23:26:40 KST
        let reset = 1_738_420_000;
        let runs_out = |before: i64| AlertKind::RunsOut { at: reset - before };
        let (title, body) = alert(300, 62.0, Some(reset), runs_out(3600));
        assert_eq!(title, "ChatGPT · Codex 5시간 한도가 모자랄 것 같습니다");
        assert_eq!(
            body,
            "이 속도면 2월 1일 오후 10시 26분쯤 소진 · 오후 11시 26분에 초기화 · 사용 62%"
        );
        let (_, body) = alert(10_080, 62.0, Some(reset), runs_out(86_400));
        assert_eq!(
            body,
            "이 속도면 1월 31일 오후 11시 26분쯤 소진 · 2월 1일 오후 11시 26분에 초기화 · 사용 62%"
        );
    }

    #[test]
    fn says_what_to_do_when_a_tool_stopped() {
        let stopped = |provider: &str, reason| {
            let alert = Alert {
                provider: provider.into(),
                window: None,
                kind: AlertKind::Stopped(reason),
            };
            text(&alert, TimeZone::UTC)
        };
        let (title, body) = stopped("claude-code", Reason::NotSignedIn);
        assert_eq!(title, "Claude Code 사용량을 읽지 못하고 있습니다");
        assert_eq!(body, "로그인이 풀렸습니다. 위젯에서 '로그인'을 눌러 주세요");
        let (_, body) = stopped("claude-api", Reason::NotSignedIn);
        assert!(body.contains("키를 다시 등록"), "{body}");
        // 다시 켠 뒤로 한 번도 읽지 못했으면 위젯에 값이 없다.
        let (_, body) = stopped("claude-code", Reason::PollFailed);
        assert!(body.contains("값이 보이면"), "{body}");
    }

    #[test]
    fn says_when_a_weekly_limit_resets_in_local_time() {
        // 2025-02-01 14:26:40 UTC
        let at = Some(1_738_420_000);
        let (title, body) = alert(10_080, 38.0, at, AlertKind::ResetsSoon);
        assert_eq!(title, "ChatGPT · Codex 7일 한도가 하루 안에 초기화됩니다");
        assert_eq!(body, "2월 1일 오후 11시 26분에 초기화 · 62% 남음");
        let noon = time(1_738_420_000 - 26 * 60 - 40 - 11 * 3600, TimeZone::UTC);
        assert_eq!(noon.as_deref(), Some("2월 1일 오전 3시"));
    }
}
