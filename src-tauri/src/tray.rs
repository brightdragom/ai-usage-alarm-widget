//! 트레이(Windows)와 메뉴 막대(macOS)의 요약과 메뉴.

use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};
use usage_core::{Reason, Status, UsageSnapshot, UsageWindow};

use crate::app::{self, App};
use crate::{peek, window};

const TRAY: &str = "main";
const TOGGLE: &str = "toggle";
const REFRESH: &str = "refresh";
const SETTINGS: &str = "settings";
const QUIT: &str = "quit";

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let mut tray = TrayIconBuilder::with_id(TRAY)
        .tooltip("AI 사용량")
        .menu(&menu(app, &[])?)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            TOGGLE => {
                let visible = app.state::<App>().settings().visible;
                app::set_visible(app, !visible);
            }
            REFRESH => {
                if let Some(monitor) = app.state::<App>().monitor() {
                    monitor.refresh();
                }
            }
            SETTINGS => {
                if let Err(error) = window::open_settings(app) {
                    eprintln!("설정 창을 열지 못함: {error}");
                }
            }
            QUIT => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| peek::on_tray_event(tray.app_handle(), &event));
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

pub fn update(app: &AppHandle) {
    let state = app.state::<App>();
    let snapshots = state.monitor().map(|m| m.snapshots()).unwrap_or_default();
    let Some(tray) = app.tray_by_id(TRAY) else {
        return;
    };
    let result = menu(app, &snapshots).and_then(|menu| {
        tray.set_menu(Some(menu))?;
        // macOS 메뉴 막대에는 숫자를 바로 보여주고, Windows에는 글자 자리가 없어 도움말로 보여준다.
        #[cfg(target_os = "macos")]
        tray.set_title(tightest(&snapshots).map(|(_, _, used)| format!("{used:.0}%")))?;
        Ok(())
    });
    if let Err(error) = result {
        eprintln!("트레이를 갱신하지 못함: {error}");
    }
    update_tooltip(app);
}

/// 위젯을 잠깐 띄운 동안에는 도움말이 위젯을 가리지 않게 비운다.
pub fn update_tooltip(app: &AppHandle) {
    let state = app.state::<App>();
    let snapshots = state.monitor().map(|m| m.snapshots()).unwrap_or_default();
    let text = peek::icon(app)
        .is_none()
        .then(|| match tightest(&snapshots) {
            Some((name, window, used)) => format!("{name} {} 사용 {used:.0}%", label(window)),
            None => "AI 사용량".to_owned(),
        });
    if let Some(tray) = app.tray_by_id(TRAY)
        && let Err(error) = tray.set_tooltip(text)
    {
        eprintln!("트레이의 도움말을 바꾸지 못함: {error}");
    }
}

fn menu(app: &AppHandle, snapshots: &[UsageSnapshot]) -> tauri::Result<Menu<Wry>> {
    let visible = app.state::<App>().settings().visible;
    let toggle = if visible {
        "위젯 최소화"
    } else {
        "위젯 보이기"
    };
    let mut menu = MenuBuilder::new(app);
    let lines: Vec<_> = snapshots.iter().filter_map(line).collect();
    for line in &lines {
        menu = menu.item(&MenuItemBuilder::new(line).enabled(false).build(app)?);
    }
    if !lines.is_empty() {
        menu = menu.separator();
    }
    menu.text(TOGGLE, toggle)
        .text(REFRESH, "지금 새로고침")
        .text(SETTINGS, "설정")
        .separator()
        .text(QUIT, "종료")
        .build()
}

pub fn provider_name(id: &str) -> &str {
    match id {
        "claude-code" => "Claude Code",
        "codex" => "ChatGPT · Codex",
        "antigravity" => "Antigravity(Gemini)",
        "openai-api" => "OpenAI API",
        "claude-api" => "Claude API",
        other => other,
    }
}

pub fn label(window: &UsageWindow) -> String {
    let period = match window.window_minutes {
        Some(minutes) if minutes >= 24 * 60 => format!("{}일", minutes / (24 * 60)),
        Some(minutes) => format!("{}시간", minutes / 60),
        None if window.id == "monthly_budget" => "월 예산".to_owned(),
        None => "지출 한도".to_owned(),
    };
    match &window.group {
        // "Models"를 빼야 위젯에서 기간이 잘리지 않는다. `format.ts`의 `windowLabel`과 같아야 한다.
        Some(group) => {
            let short = group
                .strip_suffix(" Models")
                .or_else(|| group.strip_suffix(" models"));
            format!("{} {period}", short.unwrap_or(group))
        }
        None => period,
    }
}

/// 메뉴에 보여줄 도구별 한 줄. 설치하지 않은 도구는 뺀다.
fn line(snapshot: &UsageSnapshot) -> Option<String> {
    if snapshot.reason == Some(Reason::NotInstalled) {
        return None;
    }
    let mut parts: Vec<_> = snapshot
        .windows
        .iter()
        .filter(|window| !window.disabled)
        .map(|window| match window.used_percent {
            Some(used) => format!("{} {used:.0}%", label(window)),
            None => format!("{} —", label(window)),
        })
        .collect();
    if parts.is_empty()
        && let Some(used) = snapshot.credits.as_ref().and_then(|c| c.used.as_ref())
    {
        parts.push(format!("이번 달 ${used}"));
    }
    match snapshot.status {
        Status::Unavailable => parts.push("확인 필요".to_owned()),
        Status::Error => parts.push("조회 실패".to_owned()),
        Status::Stale => parts.push("오래된 값".to_owned()),
        Status::Ok => {}
    }
    Some(format!(
        "{}  {}",
        provider_name(&snapshot.provider),
        parts.join(" · ")
    ))
}

fn tightest(snapshots: &[UsageSnapshot]) -> Option<(&str, &UsageWindow, f64)> {
    snapshots
        .iter()
        .flat_map(|s| s.windows.iter().map(|w| (provider_name(&s.provider), w)))
        .filter(|(_, window)| !window.disabled)
        .filter_map(|(name, window)| Some((name, window, window.used_percent?)))
        .max_by(|(_, _, a), (_, _, b)| a.total_cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 픽스처의 기대 결과를 입력으로 쓴다.
    fn expected(name: &str) -> UsageSnapshot {
        let path = format!("{}/../fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(path).unwrap();
        let fixture: serde_json::Value = serde_json::from_str(&text).unwrap();
        serde_json::from_value(fixture["expected"].clone()).unwrap()
    }

    #[test]
    fn menu_lines_show_values_or_what_to_check() {
        let line = |name| line(&expected(name)).unwrap();
        assert_eq!(
            line("claude-code/both-windows"),
            "Claude Code  5시간 24% · 7일 41%"
        );
        assert_eq!(line("codex/not-signed-in"), "ChatGPT · Codex  확인 필요");
        assert_eq!(
            line("claude-code/source-idle"),
            "Claude Code  5시간 24% · 7일 41% · 오래된 값"
        );
        assert_eq!(
            line("antigravity/cli-weekly-exhausted"),
            "Antigravity(Gemini)  Gemini 7일 100%"
        );
        assert_eq!(line("openai-api/over-budget"), "OpenAI API  월 예산 108%");
        assert_eq!(
            line("openai-api/no-spend-no-budget"),
            "OpenAI API  이번 달 $0"
        );
    }

    #[test]
    fn tightest_limit_ignores_disabled_and_unknown() {
        let snapshots = [
            expected("antigravity/amount-only-and-disabled"),
            expected("codex/additional-limit"),
        ];
        let (name, window, used) = tightest(&snapshots).unwrap();
        assert_eq!(
            (name, label(window).as_str(), used),
            ("ChatGPT · Codex", "Example Model 5시간", 70.0)
        );
        assert!(tightest(&snapshots[..1]).is_none());
    }
}
