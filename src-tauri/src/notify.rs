//! 임계값을 넘었거나 다 쓴 한도가 다시 채워졌다는 알림.

use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;
use usage_core::{Alert, AlertKind};

use crate::tray::{label, provider_name};

pub fn show(app: &AppHandle, alert: &Alert) {
    let (title, body) = text(alert);
    let result = app.notification().builder().title(title).body(body).show();
    if let Err(error) = result {
        eprintln!("알림을 보내지 못함: {error}");
    }
}

fn text(alert: &Alert) -> (String, String) {
    let used = alert.window.used_percent.unwrap_or_default();
    let (name, label) = (provider_name(&alert.provider), label(&alert.window));
    match alert.kind {
        AlertKind::Over(_) => (
            format!("{name} 사용률 {used:.0}%"),
            format!("기준: {label}"),
        ),
        AlertKind::Refilled => (
            format!("{name} 한도가 다시 채워졌습니다"),
            format!("{label} 한도 · 사용 {used:.0}%"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use usage_core::UsageWindow;

    use super::*;

    #[test]
    fn says_which_limit_and_how_much_is_used() {
        let text = |kind, used| {
            text(&Alert {
                provider: "codex".into(),
                window: UsageWindow {
                    id: "primary".into(),
                    group: None,
                    window_minutes: Some(300),
                    used_percent: Some(used),
                    resets_at: None,
                    disabled: false,
                },
                kind,
            })
        };
        let over = ("ChatGPT · Codex 사용률 84%", "기준: 5시간");
        assert_eq!(
            text(AlertKind::Over(80), 84.2),
            (over.0.into(), over.1.into())
        );
        let refilled = (
            "ChatGPT · Codex 한도가 다시 채워졌습니다",
            "5시간 한도 · 사용 2%",
        );
        assert_eq!(
            text(AlertKind::Refilled, 2.0),
            (refilled.0.into(), refilled.1.into())
        );
    }
}
