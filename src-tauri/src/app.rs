//! 앱의 상태와 설정 변경.

use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use tauri::{AppHandle, Emitter, Manager};
use usage_core::{Config, Event, Monitor, Settings, log};

use crate::peek::Peek;
use crate::{autostart, commands, notify, tray, window};

pub const USAGE_CHANGED: &str = "usage-changed";
pub const SETTINGS_CHANGED: &str = "settings-changed";

pub struct App {
    data_dir: PathBuf,
    settings: Mutex<Settings>,
    monitor: OnceLock<Monitor>,
}

impl App {
    pub fn settings(&self) -> MutexGuard<'_, Settings> {
        self.settings.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 앱이 시작하는 짧은 동안에는 `None`이다.
    pub fn monitor(&self) -> Option<&Monitor> {
        self.monitor.get()
    }

    pub fn save_settings(&self) {
        if let Err(error) = self.settings().save(&self.data_dir) {
            log::write(format_args!("설정을 저장하지 못함: {error}"));
        }
    }
}

pub fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "macos")]
    app.set_activation_policy(tauri::ActivationPolicy::Accessory);

    let config = Config::from_env()?;
    log::open(&config.data_dir);
    log::catch_panics();
    log::write(format_args!(
        "앱 시작: 버전 {}, {} {}, 시간대 {}",
        app.package_info().version,
        std::env::consts::OS,
        std::env::consts::ARCH,
        log::offset(),
    ));
    let mut settings = Settings::load(&config.data_dir).unwrap_or_else(|error| {
        log::write(format_args!("설정을 읽지 못해 기본값으로 시작함: {error}"));
        Settings::default()
    });
    let was_enabled = settings.autostart;
    match autostart::restore(app.handle(), was_enabled) {
        Ok(enabled) => settings.autostart = enabled,
        Err(error) => log::write(format_args!("자동 시작을 확인하지 못함: {error}")),
    }
    app.manage(App {
        data_dir: config.data_dir.clone(),
        settings: Mutex::new(settings.clone()),
        monitor: OnceLock::new(),
    });
    app.manage(Peek::default());
    if settings.autostart != was_enabled {
        app.state::<App>().save_settings();
    }

    let handle = app.handle();
    tray::create(handle)?;
    window::apply(handle, &settings);
    window::follow_position(handle);

    if let Ok(connector) = commands::connector()
        && let Err(error) = connector.update_copy()
    {
        log::write(format_args!(
            "statusline에 연결한 사본을 갱신하지 못함: {error}"
        ));
    }

    let events = handle.clone();
    let alerts = notify::start(handle.clone());
    let monitor = Monitor::start(config, &settings, move |event| match event {
        Event::Changed => {
            tray::update(&events);
            let _ = events.emit(USAGE_CHANGED, ());
        }
        Event::Alert(alert) => {
            let _ = alerts.send(alert);
        }
    })?;
    if app.state::<App>().monitor.set(monitor).is_err() {
        return Err(io::Error::other("setup이 두 번 실행됨").into());
    }
    Ok(())
}

/// 설정을 바꾸고 저장한 뒤 창, 트레이, 조회에 모두 반영한다.
pub fn update_settings(app: &AppHandle, change: impl FnOnce(&mut Settings)) -> Settings {
    let state = app.state::<App>();
    let settings = {
        let mut settings = state.settings();
        change(&mut settings);
        *settings = settings.clone().sanitized();
        settings.clone()
    };
    state.save_settings();
    window::apply(app, &settings);
    if let Some(monitor) = state.monitor() {
        monitor.apply(&settings);
    }
    tray::update(app);
    let _ = app.emit(SETTINGS_CHANGED, &settings);
    settings
}

pub fn set_visible(app: &AppHandle, visible: bool) {
    update_settings(app, |settings| settings.visible = visible);
}
