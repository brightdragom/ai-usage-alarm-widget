//! 한도가 초기화됐다는 소식을 휴대폰으로 보내고, 텔레그램으로 물으면 사용량을 답한다. 사용자가 켰을 때만 쓴다.
//!
//! ntfy의 알림은 채널 이름을 아는 누구나 볼 수 있어 도구 이름도 사용률도 넣지 않는다.
//! 텔레그램에는 초기화된 도구의 이름을 넣는다. 사용률은 연결한 대화에서 물었을 때만 보낸다.

pub(crate) mod answer;
pub(crate) mod ntfy;
pub mod telegram;

use std::time::Duration;

use crate::collect::Config;
use crate::recent::SentAlert;
use crate::settings::{PhoneApp, ResetAlerts, Settings};
use crate::words::{label, provider_name};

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
    /// 꺼 두었거나 아직 연결하지 않았으면 `None`. 초기화 알림을 모두 끄면 설정 화면에서도 휴대폰 알림을 고를 수 없다.
    pub fn new(settings: &Settings) -> Option<Self> {
        if !settings.phone_alerts || settings.reset_alerts == ResetAlerts::Off {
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

    /// 초기화된 한도를 알리는 글.
    pub fn reset_text(&self, resets: &[SentAlert]) -> String {
        if matches!(self, Self::Ntfy { .. }) {
            return RESET_TEXT.to_owned();
        }
        let limits: Vec<_> = resets
            .iter()
            .map(|SentAlert { alert, .. }| {
                let name = provider_name(&alert.provider);
                let label = alert.window.as_ref().map(label).unwrap_or_default();
                format!("{name} {label} 한도")
            })
            .collect();
        match limits.as_slice() {
            [limit] => format!("{limit}가 초기화됐습니다"),
            _ => format!("{RESET_TEXT}\n- {}", limits.join("\n- ")),
        }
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
