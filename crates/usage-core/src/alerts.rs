//! 사용률이 임계값을 넘었을 때 한 리셋 주기에 한 번만 알린다.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::file;
use crate::snapshot::{Status, UsageSnapshot, UsageWindow};

const SAME_PERIOD_SECS: i64 = 60;

#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub provider: String,
    pub window: UsageWindow,
    /// 넘어선 임계값 가운데 가장 높은 것.
    pub threshold: u32,
}

/// 마지막으로 알린 임계값과 그때의 리셋 시각.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Sent {
    threshold: u32,
    resets_at: Option<i64>,
}

/// 앱을 다시 켜도 같은 알림을 반복하지 않도록 파일에 남긴다.
pub(crate) struct Alerts {
    path: PathBuf,
    sent: BTreeMap<String, Sent>,
}

impl Alerts {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("alerts.json");
        let sent = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self { path, sent }
    }

    /// 새로 알릴 것을 골라 알린 것으로 기록한다.
    pub fn check(&mut self, snapshots: &[UsageSnapshot], thresholds: &[u32]) -> Vec<Alert> {
        let before = self.sent.clone();
        let mut alerts = Vec::new();
        for snapshot in snapshots.iter().filter(|s| s.status == Status::Ok) {
            for window in snapshot.windows.iter().filter(|w| !w.disabled) {
                if let Some(threshold) = self.crossed(&snapshot.provider, window, thresholds) {
                    alerts.push(Alert {
                        provider: snapshot.provider.clone(),
                        window: window.clone(),
                        threshold,
                    });
                }
            }
        }
        if self.sent != before
            && let Err(error) = self.save()
        {
            eprintln!("알림 기록을 저장하지 못함: {error}");
        }
        alerts
    }

    fn crossed(&mut self, provider: &str, window: &UsageWindow, thresholds: &[u32]) -> Option<u32> {
        let used = window.used_percent?;
        let key = format!("{provider}/{}", window.id);
        let reached = thresholds
            .iter()
            .copied()
            .filter(|threshold| used >= f64::from(*threshold))
            .max();
        let Some(threshold) = reached else {
            // 사용률이 임계값 아래로 내려갔다면 새 주기가 시작된 것이다.
            self.sent.remove(&key);
            return None;
        };
        let already_sent = self.sent.get(&key).is_some_and(|sent| {
            sent.threshold >= threshold && same_period(sent.resets_at, window.resets_at)
        });
        if already_sent {
            return None;
        }
        self.sent.insert(
            key,
            Sent {
                threshold,
                resets_at: window.resets_at,
            },
        );
        Some(threshold)
    }

    fn save(&self) -> io::Result<()> {
        file::replace(&self.path, &serde_json::to_vec(&self.sent)?)
    }
}

fn same_period(a: Option<i64>, b: Option<i64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (a - b).abs() <= SAME_PERIOD_SECS,
        // 리셋 시각을 모르면 사용률이 내려갈 때까지 같은 주기로 본다.
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;
    use crate::snapshot::{Reason, Source};

    const T: i64 = 1_738_420_000;

    fn snapshot(used: f64, resets_at: Option<i64>) -> UsageSnapshot {
        let window = UsageWindow {
            id: "five_hour".into(),
            group: None,
            window_minutes: Some(300),
            used_percent: Some(used),
            resets_at,
            disabled: false,
        };
        UsageSnapshot::measured(Provider::ClaudeCode, Source::Cli, T, vec![window])
    }

    fn sent(alerts: &mut Alerts, used: f64, resets_at: Option<i64>) -> Vec<u32> {
        let found = alerts.check(&[snapshot(used, resets_at)], &[80, 95]);
        found.into_iter().map(|alert| alert.threshold).collect()
    }

    #[test]
    fn each_threshold_fires_once_per_period_even_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        let period = Some(T + 3600);
        assert_eq!(sent(&mut alerts, 79.9, period), [0; 0]);
        assert_eq!(sent(&mut alerts, 80.0, period), [80]);
        assert_eq!(sent(&mut alerts, 85.0, Some(T + 3601)), [0; 0]);

        let mut alerts = Alerts::load(dir.path());
        assert_eq!(sent(&mut alerts, 90.0, period), [0; 0]);
        assert_eq!(sent(&mut alerts, 96.0, period), [95]);
        assert_eq!(sent(&mut alerts, 94.0, period), [0; 0]);

        let next = Some(T + 3600 + 5 * 3600);
        assert_eq!(sent(&mut alerts, 81.0, next), [80]);
    }

    #[test]
    fn a_jump_sends_only_the_highest_threshold() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        assert_eq!(sent(&mut alerts, 99.0, Some(T)), [95]);
        assert_eq!(sent(&mut alerts, 99.0, Some(T)), [0; 0]);
    }

    #[test]
    fn unknown_reset_time_rearms_when_usage_drops() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        assert_eq!(sent(&mut alerts, 85.0, None), [80]);
        assert_eq!(sent(&mut alerts, 86.0, None), [0; 0]);
        assert_eq!(sent(&mut alerts, 3.0, None), [0; 0]);
        assert_eq!(sent(&mut alerts, 85.0, None), [80]);
    }

    #[test]
    fn old_or_failed_values_do_not_alert() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        let old = snapshot(99.0, None).at(T + 3600);
        let failed = UsageSnapshot {
            status: Status::Error,
            reason: Some(Reason::PollFailed),
            ..snapshot(99.0, None)
        };
        assert!(alerts.check(&[old, failed], &[80]).is_empty());
        assert!(alerts.check(&[snapshot(99.0, None)], &[]).is_empty());
    }
}
