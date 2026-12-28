//! 최소화한 위젯을 트레이나 메뉴 막대의 아이콘에 마우스를 올린 동안만 보여준다.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use tauri::tray::TrayIconEvent;
use tauri::{AppHandle, Emitter, Manager};
use usage_core::Area;

use crate::app::App;
use crate::{tray, window};

pub const PEEK_CHANGED: &str = "peek-changed";
/// 아이콘 위를 지나가기만 할 때는 띄우지 않는다.
const HOVER: Duration = Duration::from_millis(200);
/// 아이콘에서 위젯으로 마우스를 옮기는 동안에는 닫지 않는다.
const LINGER: Duration = Duration::from_millis(400);
const POLL: Duration = Duration::from_millis(100);

#[derive(Default)]
struct State {
    /// 위젯을 잠깐 띄운 아이콘의 자리. 띄우지 않았으면 `None`.
    icon: Option<Area>,
    /// 마우스를 새로 올리거나 누를 때마다 늘어난다. 먼저 지켜보던 스레드는 이 값이 달라지면 끝난다.
    turn: u64,
}

#[derive(Default)]
pub struct Peek(Mutex<State>);

/// 잠금을 쥔 채로 창을 다루면 안 된다. 창은 메인 스레드가 다루는데, 그 스레드가 이 잠금을 기다릴 수 있다.
fn state(app: &AppHandle) -> MutexGuard<'_, State> {
    let peek = app.state::<Peek>().inner();
    peek.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 위젯을 잠깐 띄웠으면 그 아이콘의 자리.
pub fn icon(app: &AppHandle) -> Option<Area> {
    state(app).icon
}

/// Linux에서는 이벤트가 오지 않는다.
pub fn on_tray_event(app: &AppHandle, event: &TrayIconEvent) {
    match event {
        TrayIconEvent::Enter { rect, .. } => {
            let turn = next_turn(app);
            let (app, rect) = (app.clone(), *rect);
            thread::spawn(move || {
                thread::sleep(HOVER);
                if let Err(error) = watch(&app, rect, turn) {
                    eprintln!("최소화한 위젯을 잠깐 띄우지 못함: {error}");
                    close(&app);
                }
            });
        }
        // 누르면 메뉴가 열린다. 위젯이 메뉴와 겹치지 않게 닫는다.
        TrayIconEvent::Click { .. } => {
            next_turn(app);
            close(app);
        }
        _ => {}
    }
}

fn next_turn(app: &AppHandle) -> u64 {
    let mut state = state(app);
    state.turn += 1;
    state.turn
}

fn watch(app: &AppHandle, rect: tauri::Rect, turn: u64) -> tauri::Result<()> {
    let icon = window::icon_area(app, rect)?;
    // 벗어났다는 이벤트는 오지 않을 때가 있어 마우스의 위치를 직접 확인한다.
    let over_icon = || window::cursor(app).map(|cursor| icon.contains(cursor));
    if self::icon(app).is_none() {
        let minimized = !app.state::<App>().settings().visible;
        if !minimized || state(app).turn != turn || !over_icon()? {
            return Ok(());
        }
        state(app).icon = Some(icon);
        tray::update_tooltip(app);
        let _ = app.emit(PEEK_CHANGED, true);
        window::show_beside(app, icon)?;
    }

    let mut seen = Instant::now();
    while state(app).turn == turn && self::icon(app).is_some() {
        if over_icon()? || window::is_hovered(app)? {
            seen = Instant::now();
        } else if seen.elapsed() > LINGER {
            close(app);
        }
        thread::sleep(POLL);
    }
    // 띄우는 사이에 아이콘을 눌렀으면 닫은 뒤에 창이 나타났을 수 있다.
    if self::icon(app).is_none() && !app.state::<App>().settings().visible {
        window::hide(app);
    }
    Ok(())
}

/// 잠깐 띄운 위젯을 다시 숨긴다.
fn close(app: &AppHandle) {
    if icon(app).is_none() {
        return;
    }
    window::hide(app);
    finish(app);
}

/// 잠깐 띄운 상태를 끝낸다. 창은 그대로 둔다.
pub fn finish(app: &AppHandle) {
    state(app).icon = None;
    tray::update_tooltip(app);
    let _ = app.emit(PEEK_CHANGED, false);
}
