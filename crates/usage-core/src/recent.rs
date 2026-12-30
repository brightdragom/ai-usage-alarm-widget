//! 최근에 보낸 알림. 이상한 알림이 왔을 때 언제 왜 보냈는지 설정 화면에서 확인하게 한다.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::alerts::{Alert, AlertKind, same_period};
use crate::file;
use crate::log;

const KEPT: usize = 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SentAlert {
    pub at: i64,
    pub alert: Alert,
    /// 휴대폰으로 보낼 알림이 아니면 `None`.
    pub phone: Option<PhoneStatus>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhoneStatus {
    Sending,
    Sent,
    Failed,
    /// 초기화될 시각에 맞춰 미리 맡겨 두었다.
    Scheduled,
    /// 초기화된 지 오래되어 보내지 않았다.
    TooOld,
}

pub(crate) struct Recent {
    path: PathBuf,
    /// 오래된 것이 앞에 온다.
    items: Vec<SentAlert>,
}

impl SentAlert {
    /// 초기화된 시각. 모르면 알아챈 시각.
    pub(crate) fn reset_at(&self) -> i64 {
        match self.alert.kind {
            AlertKind::Reset { at: Some(at), .. } => at.min(self.at),
            _ => self.at,
        }
    }
}

impl Recent {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("recent-alerts.json");
        let items = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        let mut recent = Self { path, items };
        // 보내지 못한 소식은 앱을 끄면 잊는다.
        recent.finish_sending(&recent.unsent(), PhoneStatus::Failed);
        recent
    }

    /// 새것이 앞에 온다.
    pub fn list(&self) -> Vec<SentAlert> {
        self.items.iter().rev().cloned().collect()
    }

    /// 다 넣은 뒤에 `save`를 불러야 파일에 남는다.
    pub fn push(&mut self, item: SentAlert) {
        self.items.push(item);
        while self.items.len() > KEPT {
            // 휴대폰으로 아직 보내지 못한 소식은 밀어내지 않는다.
            let done = |item: &SentAlert| item.phone != Some(PhoneStatus::Sending);
            self.items
                .remove(self.items.iter().position(done).unwrap_or(0));
        }
    }

    /// 휴대폰으로 아직 보내지 못한 소식.
    pub fn unsent(&self) -> Vec<SentAlert> {
        let sending = |item: &&SentAlert| item.phone == Some(PhoneStatus::Sending);
        self.items.iter().filter(sending).cloned().collect()
    }

    /// 같은 때 초기화된 한도의 소식을 휴대폰으로 이미 보냈거나 보내는 중이면 그 상태.
    pub fn told(&self, reset_at: i64) -> Option<PhoneStatus> {
        use PhoneStatus::{Scheduled, Sending, Sent};
        self.items.iter().rev().find_map(|item| {
            match item.alert.kind {
                AlertKind::Reset { at: Some(at), .. } if same_period(Some(at), Some(reset_at)) => {
                    item.phone
                }
                _ => None,
            }
            .filter(|phone| matches!(phone, Sending | Sent | Scheduled))
        })
    }

    /// `sent`를 보내는 동안 늦게 확인한, 같은 때 초기화된 다른 한도의 소식까지 고른다.
    pub fn told_by(&self, sent: &[SentAlert]) -> Vec<SentAlert> {
        let at = |one: &SentAlert| match one.alert.kind {
            AlertKind::Reset { at, .. } => at,
            _ => None,
        };
        let mut told = self.unsent();
        told.retain(|one| {
            sent.contains(one)
                || at(one).is_some() && sent.iter().any(|sent| same_period(at(sent), at(one)))
        });
        told
    }

    /// 보내는 동안 새로 들어온 소식은 그대로 두게 끝난 것만 준다.
    pub fn finish_sending(&mut self, finished: &[SentAlert], status: PhoneStatus) {
        let mut changed = false;
        for item in &mut self.items {
            if item.phone == Some(PhoneStatus::Sending) && finished.contains(item) {
                item.phone = Some(status);
                changed = true;
            }
        }
        if changed {
            self.save();
        }
    }

    pub fn save(&self) {
        let result = serde_json::to_vec(&self.items)
            .map_err(io::Error::from)
            .and_then(|text| file::replace(&self.path, &text));
        if let Err(error) = result {
            log::write(format_args!("최근 알림을 저장하지 못함: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::UsageWindow;

    #[test]
    fn an_unsent_reset_is_kept_however_many_alerts_follow() {
        let dir = tempfile::tempdir().unwrap();
        let mut recent = Recent::load(dir.path());
        recent.push(reset(1, Some(PhoneStatus::Sending)));
        for at in 2..40 {
            recent.push(reset(at, None));
        }
        assert_eq!(recent.list().len(), KEPT);
        assert_eq!(recent.unsent().len(), 1);
    }

    fn reset(at: i64, phone: Option<PhoneStatus>) -> SentAlert {
        SentAlert {
            at,
            alert: Alert {
                provider: "codex".into(),
                window: Some(UsageWindow {
                    id: "codex:300".into(),
                    group: None,
                    window_minutes: Some(300),
                    used_percent: Some(1.0),
                    resets_at: None,
                    disabled: false,
                }),
                kind: AlertKind::Reset {
                    before: 90,
                    at: Some(at),
                },
            },
            phone,
        }
    }

    #[test]
    fn keeps_the_latest_twenty_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut recent = Recent::load(dir.path());
        assert!(recent.list().is_empty());
        for at in 0..25 {
            recent.push(reset(at * 1000, None));
        }
        recent.save();
        let times: Vec<_> = recent.list().iter().map(|item| item.at).collect();
        assert_eq!((times.len(), times[0], times[19]), (20, 24_000, 5_000));
        assert_eq!(Recent::load(dir.path()).list(), recent.list());

        // 읽을 수 없는 파일이면 새로 시작한다.
        fs::write(dir.path().join("recent-alerts.json"), "{").unwrap();
        assert!(Recent::load(dir.path()).list().is_empty());
    }

    #[test]
    fn a_message_left_unsent_when_the_app_closed_is_not_shown_as_sending() {
        let dir = tempfile::tempdir().unwrap();
        let mut recent = Recent::load(dir.path());
        let phones = [Some(PhoneStatus::Sent), None, Some(PhoneStatus::Sending)];
        for phone in phones {
            recent.push(reset(1000, phone));
        }
        recent.save();
        assert_eq!(recent.told(1030), Some(PhoneStatus::Sending));
        assert_eq!(recent.told(5000), None);
        let shown = Recent::load(dir.path()).list();
        let phones: Vec<_> = shown.iter().map(|item| item.phone).collect();
        let expected = [Some(PhoneStatus::Failed), None, Some(PhoneStatus::Sent)];
        assert_eq!(phones, expected);
    }
}
