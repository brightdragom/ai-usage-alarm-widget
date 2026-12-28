//! 위젯 창과 설정 창.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, Window, WindowEvent,
};
use usage_core::{Area, Position, Screen, Settings, WindowSize, beside, describe, place};

use crate::app::{self, App};
use crate::peek;

const WIDGET: &str = "widget";
const SETTINGS: &str = "settings";
const MAX_SIZE: f64 = 4000.0;
/// 좌표를 정수로 바꾸면서 생기는 차이. 이보다 가까우면 같은 자리로 본다.
const SAME_PLACE: f64 = 2.0;
/// 끌어서 옮기는 동안에는 저장하지 않는다.
const MOVE_SETTLED: Duration = Duration::from_millis(500);
/// 모니터 구성이 바뀌었는지 확인하는 간격. 알려주는 이벤트가 없다.
const SCREEN_CHECK: Duration = Duration::from_secs(5);

fn widget(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(WIDGET)
}

pub fn apply(app: &AppHandle, settings: &Settings) {
    let Some(window) = widget(app) else { return };
    let peeking = peek::icon(app).is_some();
    let result = (|| {
        let shown = window.is_visible()?;
        if settings.visible {
            window.set_always_on_top(settings.always_on_top)?;
            if !shown || peeking {
                restore_position(&window, settings)?;
            }
            if !shown {
                show(&window)?;
            }
        } else if shown && !peeking {
            window.hide()?;
        }
        tauri::Result::Ok(())
    })();
    if settings.visible && peeking {
        peek::finish(app);
    }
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

/// 최소화한 위젯을 아이콘 옆에 잠깐 띄운다. 항상 위에 두지 않는 설정이어도 가려지면 볼 수 없으므로 위에 띄운다.
pub fn show_beside(app: &AppHandle, icon: Area) -> tauri::Result<()> {
    let Some(window) = widget(app) else {
        return Ok(());
    };
    window.set_always_on_top(true)?;
    move_to(&window, beside(icon, &screens(&window)?, size(&window)?))?;
    show(&window)
}

pub fn hide(app: &AppHandle) {
    if let Some(window) = widget(app)
        && let Err(error) = window.hide()
    {
        eprintln!("위젯을 숨기지 못함: {error}");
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
pub fn fit(app: &AppHandle, width: f64, height: f64) -> tauri::Result<()> {
    let Some(window) = widget(app) else {
        return Ok(());
    };
    let settings = app.state::<App>().settings().clone();
    let fitted = WindowSize {
        width: width.clamp(1.0, MAX_SIZE),
        height: height.clamp(1.0, MAX_SIZE),
    };
    if let Some(icon) = peek::icon(app) {
        window.set_size(LogicalSize::new(fitted.width, fitted.height))?;
        return move_to(&window, beside(icon, &screens(&window)?, fitted));
    }
    // 사용자가 끌고 있는 창을 저장된 자리로 되돌리면 안 된다.
    let settled = is_in_place(&window, &settings, size(&window)?)?;
    window.set_size(LogicalSize::new(fitted.width, fitted.height))?;
    if settled {
        move_into_place(&window, &settings, fitted)?;
    }
    Ok(())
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
    // 위젯을 닫으면 앱을 끝내는 대신 최소화한다. 종료는 트레이에서 한다.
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
    move_into_place(window, settings, size(window)?)
}

/// 저장된 자리와 창의 크기로 정한 위치로 옮긴다.
fn move_into_place(
    window: &WebviewWindow,
    settings: &Settings,
    size: WindowSize,
) -> tauri::Result<()> {
    let target = place(settings.position.as_ref(), &screens(window)?, size);
    move_to(window, target)
}

fn move_to(window: &WebviewWindow, target: Option<(f64, f64)>) -> tauri::Result<()> {
    match target {
        Some((x, y)) if cfg!(target_os = "macos") => {
            window.set_position(LogicalPosition::new(x, y))
        }
        Some((x, y)) => window.set_position(PhysicalPosition::new(x, y)),
        None => Ok(()),
    }
}

fn coordinates(window: &WebviewWindow) -> tauri::Result<(f64, f64)> {
    let unit = unit(window.scale_factor()?);
    let position = window.outer_position()?;
    Ok((f64::from(position.x) / unit, f64::from(position.y) / unit))
}

/// 마우스의 화면 좌표.
pub fn cursor(app: &AppHandle) -> tauri::Result<(f64, f64)> {
    let position = app.cursor_position()?;
    // macOS는 주 모니터의 배율을 곱해서 돌려준다.
    let primary = app.primary_monitor()?;
    let unit = unit(primary.map_or(1.0, |monitor| monitor.scale_factor()));
    Ok((position.x / unit, position.y / unit))
}

pub fn is_hovered(app: &AppHandle) -> tauri::Result<bool> {
    let Some(window) = widget(app) else {
        return Ok(false);
    };
    let (x, y) = coordinates(&window)?;
    let size = window.inner_size()?;
    let unit = unit(window.scale_factor()?);
    let area = Area {
        x,
        y,
        width: f64::from(size.width) / unit,
        height: f64::from(size.height) / unit,
    };
    Ok(area.contains(cursor(app)?))
}

/// 트레이 아이콘의 자리를 화면 좌표로 바꾼다.
pub fn icon_area(app: &AppHandle, rect: tauri::Rect) -> tauri::Result<Area> {
    let area = |unit: f64| {
        let position = rect.position.to_physical::<f64>(1.0);
        let size = rect.size.to_physical::<f64>(1.0);
        Area {
            x: position.x / unit,
            y: position.y / unit,
            width: size.width / unit,
            height: size.height / unit,
        }
    };
    // macOS는 아이콘이 있는 모니터의 배율을 곱해서 알려준다. 되돌렸을 때 그 모니터 안에 들어오는 배율을 찾는다.
    for monitor in app.available_monitors()? {
        let unit = unit(monitor.scale_factor());
        let (position, size) = (monitor.position(), monitor.size());
        let screen = Area {
            x: f64::from(position.x) / unit,
            y: f64::from(position.y) / unit,
            width: f64::from(size.width) / unit,
            height: f64::from(size.height) / unit,
        };
        let icon = area(unit);
        if screen.contains((icon.x + icon.width / 2.0, icon.y + icon.height / 2.0)) {
            return Ok(icon);
        }
    }
    Ok(area(1.0))
}

/// 앱이 정한 자리에 있는지. 아니면 사용자가 옮긴 것이다.
fn is_in_place(
    window: &WebviewWindow,
    settings: &Settings,
    size: WindowSize,
) -> tauri::Result<bool> {
    let (x, y) = coordinates(window)?;
    let expected = place(settings.position.as_ref(), &screens(window)?, size);
    Ok(expected
        .is_none_or(|(left, top)| (x - left).abs() <= SAME_PLACE && (y - top).abs() <= SAME_PLACE))
}

fn current_position(window: &WebviewWindow) -> tauri::Result<Option<Position>> {
    let position = coordinates(window)?;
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
            // 아이콘 옆에 잠깐 띄운 자리는 사용자가 정한 자리가 아니다.
            if peek::icon(&app).is_some() {
                continue;
            }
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

/// 크기가 바뀌어 앱이 옮긴 자리는 저장하지 않는다. 저장하면 원래 크기로 돌아가도 원래 자리로 가지 못한다.
fn remember(app: &AppHandle, window: &WebviewWindow) {
    let state = app.state::<App>();
    let saved = state.settings().clone();
    let settled = size(window).and_then(|size| is_in_place(window, &saved, size));
    if settled.unwrap_or(true) {
        return;
    }
    let Ok(Some(position)) = current_position(window) else {
        return;
    };
    let mut settings = state.settings();
    settings.position = Some(position);
    drop(settings);
    state.save_settings();
}
