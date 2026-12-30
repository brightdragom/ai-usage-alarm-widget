//! 한도가 초기화됐다는 소식을 휴대폰으로 보낸다. 사용자가 켰을 때만 쓴다.
//!
//! 보내는 것은 아래의 문장뿐이다. 도구 이름이나 사용률은 보내지 않는다.

pub(crate) mod ntfy;
pub mod telegram;

use std::time::Duration;

use crate::collect::Config;
use crate::settings::{PhoneApp, Settings};

pub(crate) const RESET_TEXT: &str = "AI 사용 한도가 초기화됐습니다";
pub(crate) const TEST_TEXT: &str = "시험 알림입니다. 한도가 초기화되면 이렇게 알려 드립니다";

pub(crate) const TIMEOUT: Duration = Duration::from_secs(15);

/// 알림을 보낼 곳.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    Ntfy { topic: String },
    Telegram,
}

impl Target {
    /// 꺼 두었거나 아직 연결하지 않았으면 `None`.
    pub fn new(settings: &Settings) -> Option<Self> {
        if !settings.phone_alerts {
            return None;
        }
        match settings.phone_app {
            PhoneApp::Ntfy => settings
                .phone_topic
                .clone()
                .map(|topic| Self::Ntfy { topic }),
            PhoneApp::Telegram => settings.telegram_bot.is_some().then_some(Self::Telegram),
        }
    }

    /// 앞으로 올 시각에 맞춰 미리 맡길 수 있는지.
    pub fn can_schedule(&self) -> bool {
        matches!(self, Self::Ntfy { .. })
    }

    pub fn send(&self, config: &Config, text: &str) -> Result<(), String> {
        let base = config.phone_base.as_deref();
        match self {
            Self::Ntfy { topic } => ntfy::send(base, topic, text, None, TIMEOUT),
            Self::Telegram => {
                let chat = (config.secret)(telegram::SECRET)
                    .ok_or("저장한 토큰을 찾지 못했습니다. 연결을 해제하고 다시 연결해 주세요")?;
                telegram::send(base, &chat, text, TIMEOUT)
            }
        }
    }
}
