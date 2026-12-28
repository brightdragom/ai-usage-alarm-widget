//! 사용률이 임계값을 넘었을 때 한 리셋 주기에 한 번만 알리고, 다 쓴 한도가 다시 채워지면 알린다.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::file;
use crate::provider::Provider;
use crate::snapshot::{Status, UsageSnapshot, UsageWindow};

const SAME_PERIOD_SECS: i64 = 60;
/// 리셋 시각으로 새 기간인지 알 수 없을 때, 이 아래로 내려가야 다시 채워진 것으로 본다.
/// 같은 기간에 99%와 100%를 오가는 것은 채워진 것이 아니다.
const REFILLED_BELOW: f64 = 90.0;
/// 컴퓨터를 오래 껐다 켰을 때, 채워진 지 이만큼 지난 소식은 알리지 않는다.
const OLD_NEWS_SECS: i64 = 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub provider: String,
    pub window: UsageWindow,
    pub kind: AlertKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    /// 임계값을 넘었다. 넘어선 임계값 가운데 가장 높은 것.
    Over(u32),
    /// 다 쓴 한도가 다시 채워졌다.
    Refilled,
}

/// 마지막으로 알린 임계값과 그때의 리셋 시각.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Sent {
    threshold: u32,
    resets_at: Option<i64>,
}

/// 앱을 다시 켜도 같은 알림을 반복하지 않고, 꺼져 있는 동안 채워진 것도 알 수 있게 파일에 남긴다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    /// 다 쓴 한도와 그때 알려진 리셋 시각.
    #[serde(default)]
    exhausted: BTreeMap<String, Option<i64>>,
    /// `exhausted`가 없던 버전의 파일은 이것만 최상위에 두었다.
    #[serde(flatten)]
    sent: BTreeMap<String, Sent>,
}

pub(crate) struct Alerts {
    path: PathBuf,
    record: Record,
}

impl Alerts {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("alerts.json");
        let record = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self { path, record }
    }

    /// 새로 알릴 것을 골라 알린 것으로 기록한다.
    pub fn check(
        &mut self,
        snapshots: &[UsageSnapshot],
        thresholds: &[u32],
        refills: bool,
    ) -> Vec<Alert> {
        let before = self.record.clone();
        let mut alerts = Vec::new();
        for snapshot in snapshots.iter().filter(|s| s.status == Status::Ok) {
            for window in snapshot.windows.iter().filter(|w| !w.disabled) {
                let over = self.crossed(&snapshot.provider, window, thresholds);
                let refilled = self.refilled(snapshot, window) && refills;
                let kinds = [
                    over.map(AlertKind::Over),
                    refilled.then_some(AlertKind::Refilled),
                ];
                alerts.extend(kinds.into_iter().flatten().map(|kind| Alert {
                    provider: snapshot.provider.clone(),
                    window: window.clone(),
                    kind,
                }));
            }
        }
        if self.record != before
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
            self.record.sent.remove(&key);
            return None;
        };
        let already_sent = self.record.sent.get(&key).is_some_and(|sent| {
            sent.threshold >= threshold && same_period(sent.resets_at, window.resets_at)
        });
        if already_sent {
            return None;
        }
        self.record.sent.insert(
            key,
            Sent {
                threshold,
                resets_at: window.resets_at,
            },
        );
        Some(threshold)
    }

    /// 다 썼던 한도가 다시 채워져 그 도구를 쓸 수 있게 됐는지.
    fn refilled(&mut self, snapshot: &UsageSnapshot, window: &UsageWindow) -> bool {
        // 월 예산은 사용자가 정한 금액이라 다 써도 막히지 않는다.
        if Provider::from_id(&snapshot.provider).is_none_or(Provider::is_api) {
            return false;
        }
        let Some(used) = window.used_percent else {
            return false;
        };
        let key = format!("{}/{}", snapshot.provider, window.id);
        let exhausted = &mut self.record.exhausted;
        let known = exhausted.get(&key).copied();
        if is_exhausted(window) {
            exhausted.insert(key, window.resets_at.or(known.flatten()));
            return false;
        }
        let Some(resets_at) = known else {
            return false;
        };
        if same_period(resets_at, window.resets_at) && used >= REFILLED_BELOW {
            return false;
        }
        exhausted.remove(&key);
        let old_news = resets_at
            .zip(snapshot.observed_at)
            .is_some_and(|(at, now)| now - at > OLD_NEWS_SECS);
        !old_news && !is_blocked(snapshot, window)
    }

    fn save(&self) -> io::Result<()> {
        file::replace(&self.path, &serde_json::to_vec(&self.record)?)
    }
}

/// 화면에 100%로 보이는지.
fn is_exhausted(window: &UsageWindow) -> bool {
    window
        .used_percent
        .is_some_and(|used| used.round() >= 100.0)
}

/// 이 한도가 채워져도 함께 걸리는 다른 한도를 다 써서 쓸 수 없는지. 모델별 한도는 다른 모델을 막지 않는다.
fn is_blocked(snapshot: &UsageSnapshot, window: &UsageWindow) -> bool {
    snapshot.windows.iter().any(|other| {
        other.id != window.id
            && !other.disabled
            && is_exhausted(other)
            && (other.group.is_none() || other.group == window.group)
    })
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
        let found = alerts.check(&[snapshot(used, resets_at)], &[80, 95], false);
        let over = |alert: Alert| match alert.kind {
            AlertKind::Over(threshold) => threshold,
            AlertKind::Refilled => panic!("꺼 둔 알림이 나옴"),
        };
        found.into_iter().map(over).collect()
    }

    /// 다시 채워졌다고 알린 한도의 이름.
    fn refilled(alerts: &mut Alerts, snapshot: UsageSnapshot) -> Vec<String> {
        let found = alerts.check(&[snapshot], &[], true);
        assert!(found.iter().all(|alert| alert.kind == AlertKind::Refilled));
        found.into_iter().map(|alert| alert.window.id).collect()
    }

    /// 5시간, 7일, 모델별 7일 한도.
    fn three(now: i64, used: [f64; 3], five_hour_reset: i64) -> UsageSnapshot {
        let window = |id: &str, group: Option<&str>, used, resets_at| UsageWindow {
            id: id.into(),
            group: group.map(Into::into),
            window_minutes: None,
            used_percent: Some(used),
            resets_at: Some(resets_at),
            disabled: false,
        };
        let week = T + 3 * 86_400;
        let windows = vec![
            window("five_hour", None, used[0], five_hour_reset),
            window("seven_day", None, used[1], week),
            window("seven_day_opus", Some("Opus"), used[2], week),
        ];
        UsageSnapshot::measured(Provider::ClaudeCode, Source::Cli, now, windows)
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
        assert!(alerts.check(&[old, failed], &[80], true).is_empty());
        assert!(alerts.check(&[snapshot(99.0, None)], &[], true).is_empty());
    }

    #[test]
    fn a_used_up_limit_tells_once_when_it_refills() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        let (period, next) = (Some(T + 3600), Some(T + 3600 + 5 * 3600));
        let none = [""; 0];
        assert_eq!(refilled(&mut alerts, snapshot(97.0, period)), none);
        assert_eq!(refilled(&mut alerts, snapshot(3.0, next)), none); // 다 쓰지 않았다
        assert_eq!(refilled(&mut alerts, snapshot(99.6, period)), none);
        assert_eq!(refilled(&mut alerts, snapshot(99.0, period)), none); // 같은 기간의 흔들림

        let mut alerts = Alerts::load(dir.path());
        assert_eq!(refilled(&mut alerts, snapshot(2.0, next)), ["five_hour"]);
        assert_eq!(refilled(&mut alerts, snapshot(3.0, next)), none);

        // 쓰기 시작하기 전에는 리셋 시각을 알려주지 않는 도구가 있다.
        assert_eq!(refilled(&mut alerts, snapshot(100.0, period)), none);
        assert_eq!(refilled(&mut alerts, snapshot(0.0, None)), ["five_hour"]);
    }

    #[test]
    fn a_refill_is_not_announced_while_another_limit_still_blocks() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        let none = [""; 0];
        let reset = T + 3600;
        let next = reset + 5 * 3600;
        assert_eq!(
            refilled(&mut alerts, three(T, [100.0, 100.0, 40.0], reset)),
            none
        );
        assert_eq!(
            refilled(&mut alerts, three(reset + 5, [0.0, 100.0, 40.0], next)),
            none
        );
        let later = refilled(&mut alerts, three(reset + 60, [0.0, 5.0, 40.0], next));
        assert_eq!(later, ["seven_day"]);
        // 모델 하나의 한도는 전체 한도를 막지 않는다.
        assert_eq!(
            refilled(&mut alerts, three(T, [100.0, 50.0, 100.0], reset)),
            none
        );
        let later = refilled(&mut alerts, three(reset + 5, [0.0, 50.0, 100.0], next));
        assert_eq!(later, ["five_hour"]);
    }

    #[test]
    fn old_refills_and_monthly_budgets_are_not_announced() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        let none = [""; 0];
        let reset = T + 3600;
        assert_eq!(
            refilled(&mut alerts, three(T, [100.0, 50.0, 40.0], reset)),
            none
        );
        let days_later = reset + 2 * 86_400;
        let back = three(days_later, [0.0, 50.0, 40.0], days_later + 3600);
        assert_eq!(refilled(&mut alerts, back), none);

        let budget = |used, resets_at| UsageSnapshot {
            provider: Provider::OpenAiApi.id().into(),
            ..snapshot(used, Some(resets_at))
        };
        assert_eq!(refilled(&mut alerts, budget(108.0, reset)), none);
        assert_eq!(
            refilled(&mut alerts, budget(0.0, reset + 30 * 86_400)),
            none
        );
    }

    #[test]
    fn records_from_the_previous_version_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let old = format!(r#"{{"claude-code/five_hour":{{"threshold":80,"resets_at":{T}}}}}"#);
        fs::write(dir.path().join("alerts.json"), old).unwrap();
        let mut alerts = Alerts::load(dir.path());
        assert_eq!(sent(&mut alerts, 85.0, Some(T)), [0; 0]);
        assert_eq!(sent(&mut alerts, 96.0, Some(T)), [95]);
        assert_eq!(sent(&mut Alerts::load(dir.path()), 96.0, Some(T)), [0; 0]);
    }
}
