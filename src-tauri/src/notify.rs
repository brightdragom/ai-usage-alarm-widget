//! 임계값 알림.

use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;
use usage_core::Alert;

use crate::tray::{label, provider_name};

pub fn show(app: &AppHandle, alert: &Alert) {
    let used = alert.window.used_percent.unwrap_or_default();
    let result = app
        .notification()
        .builder()
        .title(format!(
            "{} 사용률 {used:.0}%",
            provider_name(&alert.provider)
        ))
        .body(format!("기준: {}", label(&alert.window)))
        .show();
    if let Err(error) = result {
        eprintln!("알림을 보내지 못함: {error}");
    }
}
