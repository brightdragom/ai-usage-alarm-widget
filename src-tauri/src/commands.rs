//! 화면에서 부르는 명령. 이름과 페이로드는 `contracts/ipc.md`를 따른다.

use std::collections::BTreeMap;
use std::path::PathBuf;

use tauri::{AppHandle, Manager, State};
use usage_core::{
    ApiKey, ConnectStep, Connection, HistorySeries, Monitor, Provider, Settings,
    StatuslineConnector, TELEGRAM_SECRET, UsageSnapshot, log, secret, telegram_link,
};

use crate::app::{self, App};
use crate::notify::ShownAlert;
use crate::{autostart, window};

type Result<T> = std::result::Result<T, String>;

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[tauri::command]
pub fn get_snapshots(app: State<'_, App>) -> Vec<UsageSnapshot> {
    app.monitor().map(|m| m.snapshots()).unwrap_or_default()
}

#[tauri::command(async)]
pub fn get_history(
    app: State<'_, App>,
    provider: &str,
    span_secs: i64,
) -> Result<Vec<HistorySeries>> {
    match app.monitor() {
        Some(monitor) => monitor.history(provider, span_secs).map_err(text),
        None => Ok(Vec::new()),
    }
}

#[tauri::command(async)]
pub fn refresh(app: State<'_, App>) {
    if let Some(monitor) = app.monitor() {
        monitor.refresh();
    }
}

#[tauri::command]
pub fn get_recent_alerts(app: State<'_, App>) -> Vec<ShownAlert> {
    let alerts = app.monitor().map(|m| m.recent_alerts()).unwrap_or_default();
    alerts.into_iter().map(ShownAlert::from).collect()
}

#[tauri::command(async)]
pub fn get_log() -> Result<String> {
    log::read().map_err(text)
}

#[tauri::command]
pub fn get_settings(app: State<'_, App>) -> Settings {
    app.settings().clone()
}

#[tauri::command(async)]
pub fn update_settings(app: AppHandle, settings: Settings) -> Settings {
    app::update_settings(&app, |current| {
        // 설정 창을 열어 둔 사이에 위젯을 옮겼을 수 있다. 위치는 창이 관리한다.
        let position = current.position.take();
        // API의 등록 여부는 키를 저장하고 지우는 명령이 관리한다. 여기서는 예산만 바꾼다.
        let mut api_budgets = std::mem::take(&mut current.api_budgets);
        for (id, budget) in &mut api_budgets {
            if let Some(new) = settings.api_budgets.get(id) {
                *budget = *new;
            }
        }
        *current = Settings {
            position,
            api_budgets,
            // 자동 시작은 `set_autostart`가 관리한다.
            autostart: current.autostart,
            // 채널은 처음 켤 때 앱이 만든다. 창에는 만들기 전의 값이 있을 수 있다.
            phone_topic: current.phone_topic.take(),
            // 봇은 연결하고 해제하는 명령이 관리한다.
            telegram_bot: current.telegram_bot.take(),
            ..settings
        };
    })
}

fn api(id: &str) -> Result<Provider> {
    Provider::from_id(id)
        .filter(|provider| provider.is_api())
        .ok_or_else(|| "모르는 API입니다".to_owned())
}

#[tauri::command(async)]
pub fn set_api_key(app: AppHandle, provider: &str, key: &str) -> Result<Settings> {
    let provider = api(provider)?;
    let key = ApiKey::parse(key).ok_or("키에 쓸 수 없는 글자가 있습니다. 다시 복사해 주세요")?;
    secret::save(provider.id(), &key)?;
    let replaced = app
        .state::<App>()
        .settings()
        .api_budgets
        .contains_key(provider.id());
    let settings = app::update_settings(&app, |settings| {
        let id = provider.id().to_owned();
        settings.api_budgets.entry(id).or_default();
    });
    // 새로 등록한 API는 설정이 바뀌면서 이미 조회를 시작했다.
    if replaced && let Some(monitor) = app.state::<App>().monitor() {
        monitor.key_changed(provider);
    }
    Ok(settings)
}

#[tauri::command(async)]
pub fn delete_api_key(app: AppHandle, provider: &str) -> Result<Settings> {
    let provider = api(provider)?;
    secret::delete(provider.id())?;
    Ok(app::update_settings(&app, |settings| {
        settings.api_budgets.remove(provider.id());
    }))
}

fn tool(id: &str) -> Result<Provider> {
    Provider::from_id(id)
        .filter(|provider| !provider.is_api())
        .ok_or_else(|| "모르는 도구입니다".to_owned())
}

/// 로그인을 기다리는 동안 몇 분이고 멈춰 있으므로 다른 명령과 스레드를 나눠 쓰지 않는다.
#[tauri::command]
pub async fn connect_tool(app: AppHandle, provider: String) -> Result<()> {
    let provider = tool(&provider)?;
    let connect = move || match app.state::<App>().monitor() {
        Some(monitor) => monitor.connect(provider).map_err(text),
        None => Ok(()),
    };
    tauri::async_runtime::spawn_blocking(connect)
        .await
        .map_err(text)?
}

#[tauri::command]
pub fn cancel_connect_tool(app: State<'_, App>, provider: &str) -> Result<()> {
    let provider = tool(provider)?;
    if let Some(monitor) = app.monitor() {
        monitor.cancel_connect(provider);
    }
    Ok(())
}

#[tauri::command]
pub fn get_connecting(app: State<'_, App>) -> BTreeMap<&'static str, ConnectStep> {
    app.monitor().map(|m| m.connecting()).unwrap_or_default()
}

#[tauri::command(async)]
pub fn get_autostart(app: AppHandle) -> Result<bool> {
    autostart::is_enabled(&app).map_err(text)
}

#[tauri::command(async)]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool> {
    autostart::set(&app, enabled).map_err(text)
}

pub fn connector() -> Result<StatuslineConnector> {
    let bridge = bridge_path().ok_or("앱에 포함된 usage-bridge를 찾을 수 없습니다")?;
    StatuslineConnector::new(bridge).ok_or_else(|| "홈 폴더를 찾을 수 없습니다".to_owned())
}

/// 설치 파일은 `usage-bridge`를 앱 실행 파일과 같은 폴더에 둔다.
/// 개발 빌드에는 없거나, 예전 `build.rs`가 만든 빈 파일이 남아 있을 수 있다. 그것을 사용자의 설정에 연결하면 안 된다.
fn bridge_path() -> Option<PathBuf> {
    let name = format!("usage-bridge{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::current_exe().ok()?.with_file_name(name);
    path.metadata()
        .is_ok_and(|file| file.len() > 0)
        .then_some(path)
}

#[tauri::command(async)]
pub fn get_connection() -> Result<Connection> {
    connector()?.state().map_err(text)
}

#[tauri::command(async)]
pub fn set_connected(connected: bool) -> Result<Connection> {
    let connector = connector()?;
    if connected {
        connector.connect().map_err(text)?;
    } else {
        connector.disconnect().map_err(text)?;
    }
    connector.state().map_err(text)
}

#[tauri::command(async)]
pub fn test_phone_alert(app: State<'_, App>) -> Result<()> {
    app.monitor().map_or(Ok(()), Monitor::test_phone)
}

/// 봇의 아이디를 돌려준다. 봇에게 `code`를 보낸 사람이 있으면 연결까지 마친다. 화면은 그때까지 되풀이해 부른다.
#[tauri::command(async)]
pub fn connect_telegram(app: AppHandle, token: &str, code: &str) -> Result<String> {
    let bot = app
        .state::<App>()
        .monitor()
        .ok_or("앱이 아직 시작하는 중입니다")?
        .find_telegram(token, code)?;
    if let Some(secret) = bot.secret {
        secret::save(TELEGRAM_SECRET, &secret)?;
        app::update_settings(&app, |settings| {
            settings.telegram_bot = Some(bot.name.clone());
        });
    }
    Ok(bot.name)
}

#[tauri::command(async)]
pub fn disconnect_telegram(app: AppHandle) -> Result<Settings> {
    secret::delete(TELEGRAM_SECRET)?;
    Ok(app::update_settings(&app, |settings| {
        settings.telegram_bot = None;
    }))
}

#[tauri::command(async)]
pub fn open_telegram(name: &str, code: Option<&str>) -> Result<()> {
    let link = telegram_link(name, code).ok_or("모르는 봇입니다")?;
    open::that_detached(link).map_err(|_| "브라우저를 열지 못했습니다".to_owned())
}

// Windows에서는 동기 명령 안에서 창을 만들면 멈춘다.
#[tauri::command(async)]
pub fn open_settings(app: AppHandle) -> Result<()> {
    window::open_settings(&app).map_err(text)
}

#[tauri::command]
pub fn get_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command(async)]
pub fn fit_widget(app: AppHandle, width: f64, height: f64) -> Result<()> {
    window::fit(&app, width, height).map_err(text)
}
