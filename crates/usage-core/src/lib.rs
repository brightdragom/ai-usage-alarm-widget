//! AI 도구의 사용량을 수집하고 하나의 형식으로 다루는 핵심 로직.
//!
//! 도구의 자격증명은 읽지 않는다. 공식 CLI를 실행해 그 출력만 해석한다.

mod alerts;
mod api;
mod collect;
mod connect;
mod connection;
mod file;
mod forecast;
mod freshness;
mod history;
mod locate;
pub mod log;
mod monitor;
mod number;
mod phone;
mod placement;
mod process;
mod provider;
mod recent;
mod schedule;
pub mod secret;
mod settings;
mod snapshot;
mod statusline;
mod tracker;
pub mod words;

pub use alerts::{Alert, AlertKind};
pub use collect::{Config, collect, collect_all, data_dir, unix_now};
pub use connect::{ConnectError, ConnectStep};
pub use connection::{Connection, ConnectionError, StatuslineConnector};
pub use forecast::Forecast;
pub use history::{History, HistoryPoint, HistorySeries};
pub use monitor::{Event, Monitor};
pub use phone::telegram::{Bot as TelegramBot, SECRET as TELEGRAM_SECRET, link as telegram_link};
pub use placement::{Area, Position, Screen, WindowSize, beside, describe, place};
pub use provider::{Provider, claude_code, codex, spend};
pub use recent::{PhoneStatus, SentAlert};
pub use secret::ApiKey;
pub use settings::{Layout, PhoneApp, ResetAlerts, Settings, Theme, WidgetSize};
pub use snapshot::{
    Credits, Period, Reason, SchemaVersion, Source, Status, Unit, UsageSnapshot, UsageWindow,
};
pub use statusline::{parse as parse_statusline, record as record_statusline};
