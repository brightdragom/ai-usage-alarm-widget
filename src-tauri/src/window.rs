//! 위젯 창과 설정 창.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, Window, WindowEvent,
};
use usage_core::{Position, Screen, Settings, WidgetSize, WindowSize, describe, place};

use crate::app::{self, App};

const WIDGET: &str = "widget";
const SETTINGS: &str = "settings";
const MAX_HEIGHT: f64 = 2000.0;
/// 끌어서 옮기는 동안에는 저장하지 않는다.
const MOVE_SETTLED: Duration = Duration::from_millis(500);
/// 모니터 구성이 바뀌었는지 확인하는 간격. 알려주는 이벤트가 없다.
const SCREEN_CHECK: Duration = Duration::from_secs(5);

fn width(size: WidgetSize) -> f64 {
    // src/styles.css의 .widget 너비와 같아야 한다.
    match size {
        WidgetSize::Small => 240.0,
        WidgetSize::Medium | WidgetSize::Large => 320.0,
    }
}

fn widget(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(WIDGET)
}

pub fn apply(app: &AppHandle, settings: &Settings) {
    let Some(window) = widget(app) else { return };
    let result = (|| {
        window.set_always_on_top(settings.always_on_top)?;
        let shown = window.is_visible()?;
        if settings.visible && !shown {
            restore_position(&window, settings)?;
            show(&window)?;
        } else if !settings.visible && shown {
            window.hide()?;
        }
        tauri::Result::Ok(())
    })();
    if let Err(error) = result {
        eprintln!("위젯 창을 바꾸지 못함: {error}");
    }
}

/// 입력 중이던 창의 포커스를 뺏지 않고 띄운다.
fn show(window: &WebviewWindow) -> tauri::Result<()> {
    // Windows는 창을 띄우면서 포커스를 옮긴다. `tauri.conf.json`의 `focus`는 창을 만들 때만 적용된다.
    if cfg!(windows) {
        window.set_focusable(false)?;
        window.show()?;
        window.set_focusable(true)
    } else {
        window.show()
    }
}

/// 숨겨졌거나 다른 창에 가려진 위젯을 앞으로 가져온다.
pub fn raise(app: &AppHandle) {
    app::set_visible(app, true);
    if let Some(window) = widget(app)
        && let Err(error) = window.set_focus()
    {
        eprintln!("위젯을 앞으로 가져오지 못함: {error}");
    }
}

/// 창의 크기를 내용에 맞춘다. 투명한 빈 영역이 남으면 뒤쪽 클릭을 막는다.
pub fn fit(app: &AppHandle, height: f64) -> tauri::Result<()> {
    let Some(window) = widget(app) else {
        return Ok(());
    };
    let width = width(app.state::<App>().settings().size);
    window.set_size(LogicalSize::new(width, height.clamp(1.0, MAX_HEIGHT)))
}

pub fn open_settings(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(SETTINGS) {
        window.unminimize()?;
        return window.set_focus();
    }
    let url = WebviewUrl::App("index.html#settings".into());
    WebviewWindowBuilder::new(app, SETTINGS, url)
        .title("AI Usage Widget 설정")
        .inner_size(460.0, 720.0)
        .min_inner_size(380.0, 400.0)
        .build()?
        .set_focus()
}

pub fn on_event(window: &Window, event: &WindowEvent) {
    // 위젯을 닫으면 앱을 끝내는 대신 숨긴다. 종료는 트레이에서 한다.
    if window.label() == WIDGET
        && let WindowEvent::CloseRequested { api, .. } = event
    {
        api.prevent_close();
        app::set_visible(window.app_handle(), false);
    }
}

/// 화면 좌표 한 칸의 크기. macOS의 전역 좌표는 논리 픽셀이고, 나머지는 모니터 배율이 곱해진 물리 픽셀이다.
fn unit(scale: f64) -> f64 {
    if cfg!(target_os = "macos") {
        scale
    } else {
        1.0
    }
}

fn screens(window: &WebviewWindow) -> tauri::Result<Vec<Screen>> {
    let primary = window.primary_monitor()?;
    let monitors = window.available_monitors()?;
    let screen = |monitor: &tauri::Monitor| {
        // 작업 표시줄과 메뉴 막대를 뺀 영역이다.
        let area = monitor.work_area();
        let unit = unit(monitor.scale_factor());
        Screen {
            name: monitor.name().cloned(),
            x: f64::from(area.position.x) / unit,
            y: f64::from(area.position.y) / unit,
            width: f64::from(area.size.width) / unit,
            height: f64::from(area.size.height) / unit,
            scale: monitor.scale_factor() / unit,
            primary: primary.as_ref().is_some_and(|p| p.name() == monitor.name()),
        }
    };
    Ok(monitors.iter().map(screen).collect())
}

fn size(window: &WebviewWindow) -> tauri::Result<WindowSize> {
    let size = window.inner_size()?.to_logical(window.scale_factor()?);
    Ok(WindowSize {
        width: size.width,
        height: size.height,
    })
}

fn restore_position(window: &WebviewWindow, settings: &Settings) -> tauri::Result<()> {
    let target = place(settings.position.as_ref(), &screens(window)?, size(window)?);
    match target {
        Some((x, y)) if cfg!(target_os = "macos") => {
            window.set_position(LogicalPosition::new(x, y))
        }
        Some((x, y)) => window.set_position(PhysicalPosition::new(x, y)),
        None => Ok(()),
    }
}

fn current_position(window: &WebviewWindow) -> tauri::Result<Option<Position>> {
    let unit = unit(window.scale_factor()?);
    let position = window.outer_position()?;
    let position = (f64::from(position.x) / unit, f64::from(position.y) / unit);
    Ok(describe(position, &screens(window)?, size(window)?))
}

/// 사용자가 옮긴 자리를 저장하고, 모니터가 사라지면 위젯을 화면 안으로 되돌린다.
pub fn follow_position(app: &AppHandle) {
    let Some(window) = widget(app) else { return };
    let (moved, moves) = mpsc::channel();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Moved(_)) {
            let _ = moved.send(());
        }
    });

    let app = app.clone();
    thread::spawn(move || {
        let mut known = screens(&window).unwrap_or_default();
        loop {
            let moved = match moves.recv_timeout(SCREEN_CHECK) {
                Ok(()) => {
                    while moves.recv_timeout(MOVE_SETTLED).is_ok() {}
                    true
                }
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            let Ok(now) = screens(&window) else { continue };
            if now != known {
                // 모니터가 바뀌면 OS가 창을 옮기기도 한다. 그 자리는 저장하지 않고 원래 자리를 다시 찾는다.
                known = now;
                let settings = app.state::<App>().settings().clone();
                let _ = restore_position(&window, &settings);
                while moves.recv_timeout(MOVE_SETTLED).is_ok() {}
            } else if moved && window.is_visible().unwrap_or(false) {
                remember(&app, &window);
            }
        }
    });
}

fn remember(app: &AppHandle, window: &WebviewWindow) {
    let Ok(Some(position)) = current_position(window) else {
        return;
    };
    let state = app.state::<App>();
    let mut settings = state.settings();
    if settings.position.as_ref() == Some(&position) {
        return;
    }
    settings.position = Some(position);
    drop(settings);
    state.save_settings();
}
