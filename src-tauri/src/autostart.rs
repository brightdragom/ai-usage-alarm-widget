//! 로그인할 때 자동으로 시작하기. 등록은 운영체제가 관리하고, 설정에는 사용자가 켰다는 사실만 남긴다.

use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::{Error, ManagerExt};

use crate::app::App;

pub fn is_enabled(app: &AppHandle) -> Result<bool, Error> {
    app.autolaunch().is_enabled()
}

pub fn set(app: &AppHandle, enabled: bool) -> Result<bool, Error> {
    let autostart = app.autolaunch();
    if enabled {
        autostart.enable()?;
    } else {
        autostart.disable()?;
    }
    let enabled = autostart.is_enabled()?;
    let state = app.state::<App>();
    state.settings().autostart = enabled;
    state.save_settings();
    Ok(enabled)
}

/// 앱을 켤 때 부른다. 지금 켜져 있는지 돌려준다.
///
/// Windows 설치 프로그램은 새 버전을 설치하기 전에 이전 버전을 제거하면서 등록도 지운다.
/// 켜 둔 사용자의 등록이 사라졌으면 되살린다. 작업 관리자에서 끈 것은 등록이 남아 있으므로 그대로 둔다.
pub fn restore(app: &AppHandle, was_enabled: bool) -> Result<bool, Error> {
    let autostart = app.autolaunch();
    if was_enabled && is_removed(app) {
        autostart.enable()?;
    }
    autostart.is_enabled()
}

#[cfg(windows)]
fn is_removed(app: &AppHandle) -> bool {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

    let name = &app.package_info().name;
    ![CURRENT_USER, LOCAL_MACHINE].iter().any(|root| {
        root.open(r"Software\Microsoft\Windows\CurrentVersion\Run")
            .and_then(|key| key.get_string(name))
            .is_ok()
    })
}

/// macOS에서는 앱을 새 버전으로 바꿔도 등록이 남는다.
#[cfg(not(windows))]
fn is_removed(_: &AppHandle) -> bool {
    false
}
