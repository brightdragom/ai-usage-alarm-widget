//! 사용자 설정. `contracts/examples/settings.json`과 형식이 같아야 한다.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::file;
use crate::placement::Position;
use crate::schedule::{DEFAULT_INTERVAL_SECS, MIN_INTERVAL_SECS};

/// 빠진 항목은 기본값을 쓰고 모르는 항목은 무시한다. 앱 버전이 달라도 설정을 잃지 않기 위해서다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub size: WidgetSize,
    pub layout: Layout,
    pub theme: Theme,
    pub always_on_top: bool,
    pub visible: bool,
    /// 로그인할 때 자동으로 시작하도록 켰는지. 등록은 운영체제에 있고, 지워진 등록을 되살릴 때만 쓴다.
    pub autostart: bool,
    pub poll_interval_secs: i64,
    /// 이 사용률(%)을 넘으면 알린다. 비어 있으면 알리지 않는다.
    pub alert_percents: Vec<u32>,
    /// 다 쓴 한도가 다시 채워지면 알린다.
    pub refill_alerts: bool,
    pub hidden_providers: Vec<String>,
    /// 사용자가 정한 도구의 순서. 여기에 없는 도구는 그 뒤에 기본 순서로 놓는다.
    pub provider_order: Vec<String>,
    /// 위젯에서 그래프를 접어 둔 도구.
    pub collapsed_trends: Vec<String>,
    /// 자동으로 찾지 못할 때 사용자가 지정한 실행 파일.
    pub programs: BTreeMap<String, PathBuf>,
    /// 키를 등록한 API와 월 예산(달러). 예산을 정하지 않았으면 `None`. 키는 여기에 두지 않는다.
    pub api_budgets: BTreeMap<String, Option<f64>>,
    pub position: Option<Position>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetSize {
    Small,
    Medium,
    Large,
}

/// 도구를 쌓는 방향.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    Vertical,
    Horizontal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            size: WidgetSize::Medium,
            layout: Layout::Vertical,
            theme: Theme::System,
            always_on_top: true,
            visible: true,
            autostart: false,
            poll_interval_secs: DEFAULT_INTERVAL_SECS,
            alert_percents: vec![80, 95],
            refill_alerts: true,
            hidden_providers: Vec::new(),
            provider_order: Vec::new(),
            collapsed_trends: Vec::new(),
            programs: BTreeMap::new(),
            api_budgets: BTreeMap::new(),
            position: None,
        }
    }
}

impl Settings {
    fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("settings.json")
    }

    /// 파일이 없으면 기본값. 깨진 파일은 옆에 남겨 두고 기본값으로 시작한다.
    pub fn load(data_dir: &Path) -> io::Result<Self> {
        let path = Self::path(data_dir);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        match serde_json::from_str::<Self>(&text) {
            Ok(settings) => Ok(settings.sanitized()),
            Err(_) => {
                fs::rename(&path, path.with_extension("broken.json"))?;
                Ok(Self::default())
            }
        }
    }

    pub fn save(&self, data_dir: &Path) -> io::Result<()> {
        file::replace(&Self::path(data_dir), &serde_json::to_vec_pretty(self)?)
    }

    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.poll_interval_secs = self.poll_interval_secs.max(MIN_INTERVAL_SECS);
        for budget in self.api_budgets.values_mut() {
            *budget = budget.filter(|budget| *budget > 0.0);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_missing_unknown_and_unsafe_values() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Settings::load(dir.path()).unwrap(), Settings::default());

        let text = r#"{"size":"small","pollIntervalSecs":1,"fromTheFuture":true}"#;
        fs::write(dir.path().join("settings.json"), text).unwrap();
        let settings = Settings::load(dir.path()).unwrap();
        assert_eq!(settings.size, WidgetSize::Small);
        assert_eq!(settings.poll_interval_secs, 60);
        assert!(settings.always_on_top);
    }

    #[test]
    fn broken_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("settings.json"), "{").unwrap();
        assert_eq!(Settings::load(dir.path()).unwrap(), Settings::default());
        assert!(dir.path().join("settings.broken.json").exists());
    }
}
