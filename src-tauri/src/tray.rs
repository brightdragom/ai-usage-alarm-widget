//! 트레이(Windows)와 메뉴 막대(macOS)의 요약과 메뉴.

use jiff::tz::TimeZone;
use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};
use usage_core::{Reason, Status, UsageSnapshot, UsageWindow, log};

use crate::app::{self, App};
use crate::notify::time;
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
                    log::write(format_args!("설정 창을 열지 못함: {error}"));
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
        tray.set_title(tightest(&snapshots).map(|tight| tight.title()))?;
        Ok(())
    });
    if let Err(error) = result {
        log::change("트레이를 갱신하지 못함", error);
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
            Some(tight) => tight.tooltip(TimeZone::system()),
            None => "AI 사용량".to_owned(),
        });
    if let Some(tray) = app.tray_by_id(TRAY)
        && let Err(error) = tray.set_tooltip(text)
    {
        log::change("트레이의 도움말을 바꾸지 못함", error);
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
    let zone = TimeZone::system();
    let lines: Vec<_> = snapshots.iter().filter_map(|s| line(s, &zone)).collect();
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
        Some(group) => format!("{group} {period}"),
        None => period,
    }
}

/// 메뉴에 보여줄 도구별 한 줄. 설치하지 않은 도구는 뺀다.
fn line(snapshot: &UsageSnapshot, zone: &TimeZone) -> Option<String> {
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
    if matches!(snapshot.status, Status::Stale | Status::Error)
        && let Some(at) = measured_at(snapshot, zone)
    {
        parts.push(at);
    }
    Some(format!(
        "{}  {}",
        provider_name(&snapshot.provider),
        parts.join(" · ")
    ))
}

/// 메뉴는 열어 둔 채로 시간이 흐르므로 "5분 전" 대신 시각을 쓴다.
fn measured_at(snapshot: &UsageSnapshot, zone: &TimeZone) -> Option<String> {
    let at = time(snapshot.observed_at?, zone.clone())?;
    Some(format!("{at} 측정"))
}

/// 가장 많이 쓴 한도.
struct Tightest<'a> {
    snapshot: &'a UsageSnapshot,
    window: &'a UsageWindow,
    used: f64,
}

impl Tightest<'_> {
    /// 자리가 좁아 측정 시각은 도움말과 메뉴에서 보여준다.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn title(&self) -> String {
        let used = self.used;
        if self.snapshot.status == Status::Ok {
            format!("{used:.0}%")
        } else {
            format!("{used:.0}% (이전 값)")
        }
    }

    fn tooltip(&self, zone: TimeZone) -> String {
        let name = provider_name(&self.snapshot.provider);
        let text = format!("{name} {} 사용 {:.0}%", label(self.window), self.used);
        match measured_at(self.snapshot, &zone) {
            Some(at) => format!("{text} · {at}"),
            None => text,
        }
    }
}

fn tightest(snapshots: &[UsageSnapshot]) -> Option<Tightest<'_>> {
    snapshots
        .iter()
        .flat_map(|snapshot| {
            snapshot
                .windows
                .iter()
                .map(move |window| (snapshot, window))
        })
        .filter(|(_, window)| !window.disabled)
        .filter_map(|(snapshot, window)| {
            Some(Tightest {
                snapshot,
                window,
                used: window.used_percent?,
            })
        })
        .max_by(|a, b| a.used.total_cmp(&b.used))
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
        let line = |name| line(&expected(name), &TimeZone::UTC).unwrap();
        assert_eq!(
            line("claude-code/both-windows"),
            "Claude Code  5시간 24% · 7일 41%"
        );
        assert_eq!(line("codex/not-signed-in"), "ChatGPT · Codex  확인 필요");
        assert_eq!(
            line("claude-code/source-idle"),
            "Claude Code  5시간 24% · 7일 41% · 오래된 값 · 2월 1일 오후 2시 26분 측정"
        );
        assert_eq!(line("openai-api/over-budget"), "OpenAI API  월 예산 108%");
        assert_eq!(
            line("openai-api/no-spend-no-budget"),
            "OpenAI API  이번 달 $0"
        );
    }

    #[test]
    fn tightest_limit_ignores_disabled_and_unknown() {
        let mut unusable = expected("claude-code/both-windows");
        unusable.windows[0].used_percent = None;
        unusable.windows[1].used_percent = Some(99.0);
        unusable.windows[1].disabled = true;
        let snapshots = [unusable, expected("codex/additional-limit")];
        let tight = tightest(&snapshots).unwrap();
        assert_eq!(tight.title(), "70%");
        assert!(
            tight
                .tooltip(TimeZone::UTC)
                .starts_with("ChatGPT · Codex Example Model 5시간 사용 70% · "),
        );
        assert!(tightest(&snapshots[..1]).is_none());
    }

    #[test]
    fn an_old_value_is_marked_with_when_it_was_measured() {
        let snapshots = [expected("claude-code/source-idle")];
        let measured = snapshots[0].observed_at.unwrap();
        let at = time(measured, TimeZone::UTC).unwrap();
        let tight = tightest(&snapshots).unwrap();
        assert_eq!(tight.title(), "41% (이전 값)");
        assert_eq!(
            tight.tooltip(TimeZone::UTC),
            format!("Claude Code 7일 사용 41% · {at} 측정")
        );
    }
}
