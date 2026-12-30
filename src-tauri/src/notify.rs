//! 임계값을 넘었거나, 한도가 초기화됐거나, 곧 초기화된다는 알림.

use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;

use jiff::{Timestamp, tz::TimeZone};
use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;
use usage_core::{Alert, AlertKind, PhoneStatus, SentAlert};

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
            AlertKind::Over(_) | AlertKind::ResetsSoon => None,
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
        eprintln!("알림을 보내지 못함: {error}");
    }
}

fn text(alert: &Alert, zone: TimeZone) -> (String, String) {
    let used = alert.window.used_percent.unwrap_or_default();
    let (name, label) = (provider_name(&alert.provider), label(&alert.window));
    match alert.kind {
        AlertKind::Over(_) => (
            format!("{name} 사용률 {used:.0}%"),
            format!("기준: {label}"),
        ),
        AlertKind::Reset { before, .. } => (
            format!("{name} 한도가 초기화됐습니다"),
            format!("{label} 한도 · 사용 {before}% → {used:.0}%"),
        ),
        AlertKind::ResetsSoon => {
            let left = format!("{:.0}% 남음", 100.0 - used);
            let at = alert.window.resets_at.and_then(|at| time(at, zone));
            (
                format!("{name} {label} 한도가 하루 안에 초기화됩니다"),
                at.map_or(left.clone(), |at| format!("{at}에 초기화 · {left}")),
            )
        }
    }
}

/// 나중에 읽어도 헷갈리지 않게 "내일" 대신 날짜를 쓴다.
pub fn time(at: i64, zone: TimeZone) -> Option<String> {
    let at = Timestamp::from_second(at).ok()?.to_zoned_datetime(zone);
    let half = if at.hour() < 12 { "오전" } else { "오후" };
    let hour = (at.hour() + 11) % 12 + 1;
    let mut text = format!("{}월 {}일 {half} {hour}시", at.month(), at.day());
    if at.minute() != 0 {
        text += &format!(" {}분", at.minute());
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use usage_core::UsageWindow;

    use super::*;

    fn sample(minutes: u32, used: f64, resets_at: Option<i64>, kind: AlertKind) -> Alert {
        Alert {
            provider: "codex".into(),
            window: UsageWindow {
                id: "primary".into(),
                group: None,
                window_minutes: Some(minutes),
                used_percent: Some(used),
                resets_at,
                disabled: false,
            },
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

        let reset = AlertKind::Reset {
            before: 84,
            at: None,
        };
        let (title, body) = alert(300, 2.0, None, reset);
        assert_eq!(title, "ChatGPT · Codex 한도가 초기화됐습니다");
        assert_eq!(body, "5시간 한도 · 사용 84% → 2%");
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
