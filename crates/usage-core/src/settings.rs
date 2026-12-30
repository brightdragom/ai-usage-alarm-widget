//! 사용자 설정. `contracts/examples/settings.json`과 형식이 같아야 한다.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::file;
use crate::phone::{ntfy, telegram};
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
    /// 얼마나 쓴 한도가 초기화될 때 알릴지.
    pub reset_alerts: ResetAlerts,
    /// 많이 남은 7일 한도가 초기화되기 하루 전에 알린다.
    pub early_reset_alerts: bool,
    /// 이 속도면 초기화되기 전에 다 쓸 것 같을 때 알린다.
    pub run_out_alerts: bool,
    /// 로그인이 풀리거나 조회가 계속 실패하면 알린다.
    pub stopped_alerts: bool,
    /// 초기화를 휴대폰으로도 알린다. 외부 서버를 거치므로 사용자가 켜야만 한다.
    pub phone_alerts: bool,
    /// 휴대폰에서 알림을 받을 앱.
    pub phone_app: PhoneApp,
    /// ntfy에서 구독할 채널. 이름을 아는 사람은 알림을 볼 수 있다. ntfy로 처음 켤 때 만든다.
    pub phone_topic: Option<String>,
    /// 연결한 텔레그램 봇의 아이디. 토큰과 대화 번호는 여기에 두지 않는다.
    pub telegram_bot: Option<String>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResetAlerts {
    Off,
    /// 다 쓴 한도만.
    UsedUp,
    /// 80% 넘게 쓴 한도도.
    High,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhoneApp {
    /// 사용자가 만든 봇으로 보낸다. 앱이 켜져 있어야 보낼 수 있다.
    Telegram,
    /// 초기화 시각에 맞춰 미리 맡긴다. 컴퓨터가 꺼져 있어도 온다.
    Ntfy,
}

impl ResetAlerts {
    /// 초기화되기 전에 이만큼(%) 썼으면 알린다.
    pub(crate) fn min_used(self) -> Option<u32> {
        match self {
            Self::Off => None,
            Self::UsedUp => Some(100),
            Self::High => Some(80),
            Self::All => Some(1),
        }
    }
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
            reset_alerts: ResetAlerts::High,
            early_reset_alerts: true,
            run_out_alerts: true,
            stopped_alerts: true,
            phone_alerts: false,
            phone_app: PhoneApp::Telegram,
            phone_topic: None,
            telegram_bot: None,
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
            Ok(mut settings) => {
                settings.update_from(&text);
                Ok(settings.sanitized())
            }
            Err(_) => {
                fs::rename(&path, path.with_extension("broken.json"))?;
                Ok(Self::default())
            }
        }
    }

    /// 문제를 찾을 때 볼 선택. 채널과 봇의 이름, 파일 경로, 금액은 넣지 않는다.
    pub(crate) fn summary(&self) -> String {
        let phone = match (self.phone_alerts, self.phone_app) {
            (false, _) => "끔",
            (true, PhoneApp::Ntfy) => "ntfy",
            (true, PhoneApp::Telegram) if self.telegram_bot.is_some() => "텔레그램",
            (true, PhoneApp::Telegram) => "텔레그램(연결 전)",
        };
        format!(
            "조회 {}초, 사용률 {:?}, 초기화 {:?}, 하루 전 {}, 바닥날 예상 {}, 조회 중단 {}, 휴대폰 {phone}, 숨김 {:?}, API {:?}, 직접 고른 프로그램 {:?}",
            self.poll_interval_secs,
            self.alert_percents,
            self.reset_alerts,
            self.early_reset_alerts,
            self.run_out_alerts,
            self.stopped_alerts,
            self.hidden_providers,
            self.api_budgets.keys().collect::<Vec<_>>(),
            self.programs.keys().collect::<Vec<_>>(),
        )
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
        self.telegram_bot = self.telegram_bot.filter(|name| telegram::is_name(name));
        self.phone_topic = self.phone_topic.filter(|topic| ntfy::is_topic(topic));
        if self.phone_alerts && self.phone_app == PhoneApp::Ntfy && self.phone_topic.is_none() {
            self.phone_topic = ntfy::new_topic();
            self.phone_alerts = self.phone_topic.is_some();
        }
        self
    }

    /// 앞 버전이 쓴 파일에서 사용자가 고른 것을 이어받는다.
    fn update_from(&mut self, text: &str) {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Old {
            refill_alerts: Option<bool>,
            reset_alerts: Option<ResetAlerts>,
            phone_topic: Option<String>,
            phone_app: Option<PhoneApp>,
        }
        let Ok(old) = serde_json::from_str::<Old>(text) else {
            return;
        };
        // 0.3.0까지는 초기화 알림을 `refillAlerts`로 켜고 껐다.
        if old.refill_alerts == Some(false) && old.reset_alerts.is_none() {
            self.reset_alerts = ResetAlerts::Off;
        }
        // 0.4.0에는 ntfy뿐이었다.
        if old.phone_topic.is_some() && old.phone_app.is_none() {
            self.phone_app = PhoneApp::Ntfy;
        }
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
    fn the_summary_has_no_names_paths_or_amounts() {
        let settings = Settings {
            phone_alerts: true,
            phone_topic: Some("ai-topic".into()),
            telegram_bot: Some("my_usage_bot".into()),
            programs: BTreeMap::from([("codex".into(), "/work/secret/codex".into())]),
            api_budgets: BTreeMap::from([("openai-api".into(), Some(123.0))]),
            ..Settings::default()
        };
        let summary = settings.summary();
        assert!(summary.contains("휴대폰 텔레그램, "), "{summary}");
        for private in ["ai-topic", "my_usage_bot", "secret", "123"] {
            assert!(!summary.contains(private), "{summary}");
        }
    }

    #[test]
    fn turned_off_reset_alerts_stay_off_after_an_update() {
        let load = |text: &str| {
            let dir = tempfile::tempdir().unwrap();
            fs::write(dir.path().join("settings.json"), text).unwrap();
            Settings::load(dir.path()).unwrap().reset_alerts
        };
        assert_eq!(load(r#"{"refillAlerts":false}"#), ResetAlerts::Off);
        assert_eq!(load(r#"{"refillAlerts":true}"#), ResetAlerts::High);
        let both = r#"{"refillAlerts":false,"resetAlerts":"used_up"}"#;
        assert_eq!(load(both), ResetAlerts::UsedUp);
    }

    #[test]
    fn a_phone_channel_is_made_once_and_kept() {
        let telegram = Settings {
            phone_alerts: true,
            ..Settings::default()
        }
        .sanitized();
        assert!(telegram.phone_alerts && telegram.phone_topic.is_none());
        let on = Settings {
            phone_app: PhoneApp::Ntfy,
            ..telegram
        }
        .sanitized();
        let topic = on.phone_topic.clone().unwrap();
        assert!(ntfy::is_topic(&topic), "{topic}");
        let off = Settings {
            phone_alerts: false,
            ..on
        }
        .sanitized();
        assert_eq!(off.phone_topic, Some(topic));

        let unsafe_names = Settings {
            phone_topic: Some("a/b?c".into()),
            telegram_bot: Some("a/b?c".into()),
            ..Settings::default()
        };
        assert_eq!(unsafe_names.sanitized(), Settings::default());
    }

    #[test]
    fn phone_alerts_set_up_with_ntfy_keep_using_it_after_an_update() {
        let load = |text: &str| {
            let dir = tempfile::tempdir().unwrap();
            fs::write(dir.path().join("settings.json"), text).unwrap();
            Settings::load(dir.path()).unwrap().phone_app
        };
        let old = r#"{"phoneAlerts":true,"phoneTopic":"ai-test"}"#;
        assert_eq!(load(old), PhoneApp::Ntfy);
        assert_eq!(
            load(r#"{"phoneAlerts":false,"phoneTopic":null}"#),
            PhoneApp::Telegram
        );
        let new = r#"{"phoneTopic":"ai-test","phoneApp":"telegram"}"#;
        assert_eq!(load(new), PhoneApp::Telegram);
    }

    #[test]
    fn broken_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("settings.json"), "{").unwrap();
        assert_eq!(Settings::load(dir.path()).unwrap(), Settings::default());
        assert!(dir.path().join("settings.broken.json").exists());
    }
}
