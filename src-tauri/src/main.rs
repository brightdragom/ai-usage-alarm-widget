// 릴리스 빌드의 Windows에서 콘솔 창이 함께 뜨지 않게 한다.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autostart;
mod commands;
mod notify;
mod peek;
mod tray;
mod window;

use tauri::{Manager, RunEvent};
use tauri_plugin_autostart::MacosLauncher;

fn main() -> tauri::Result<()> {
    tauri::Builder::default()
        // 다른 플러그인보다 먼저 등록해야 두 번째 실행이 바로 끝난다.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            window::raise(app);
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshots,
            commands::get_history,
            commands::refresh,
            commands::get_recent_alerts,
            commands::get_log,
            commands::get_settings,
            commands::update_settings,
            commands::set_api_key,
            commands::delete_api_key,
            commands::connect_tool,
            commands::cancel_connect_tool,
            commands::get_connecting,
            commands::get_autostart,
            commands::set_autostart,
            commands::get_connection,
            commands::set_connected,
            commands::test_phone_alert,
            commands::connect_telegram,
            commands::disconnect_telegram,
            commands::open_telegram,
            commands::open_settings,
            commands::get_version,
            commands::fit_widget,
        ])
        .setup(app::setup)
        .on_window_event(window::on_event)
        .build(tauri::generate_context!())?
        .run(|app, event| {
            if let RunEvent::Exit = event {
                let state = app.state::<app::App>();
                state.save_settings();
                if let Some(monitor) = state.monitor() {
                    monitor.stop_connecting();
                }
                usage_core::log::write("앱 종료");
            }
        });
    Ok(())
}
