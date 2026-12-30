//! 무엇을 언제 알릴지 정한다. 같은 일은 한 번만 알린다.
//!
//! 사용률이 임계값을 넘었을 때, 초기화되기 전에 바닥날 것 같을 때, 초기화될 때와 그 전, 그리고 조회가 멈췄을 때 알린다.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::file;
use crate::log;
use crate::phone::ntfy;
use crate::provider::Provider;
use crate::schedule::{WAKE_GAP_SECS, interval_for};
use crate::settings::{ResetAlerts, Settings};
use crate::snapshot::{Reason, Status, UsageSnapshot, UsageWindow};

const SAME_PERIOD_SECS: i64 = 60;
const DAY_SECS: i64 = 24 * 60 * 60;
/// 컴퓨터를 오래 껐다 켰을 때, 초기화된 지 이만큼 지난 소식은 알리지 않는다.
const OLD_NEWS_SECS: i64 = DAY_SECS;
/// 이보다 긴 한도만 미리 알린다. 5시간 한도는 금방 다시 찬다.
const EARLY_WINDOW_MINUTES: u32 = 7 * 24 * 60;
/// 이만큼(%) 넘게 썼으면 남은 양이 적어 미리 알리지 않는다.
const EARLY_MAX_USED: f64 = 70.0;
/// 이만큼(%) 쓰기 전의 예상은 조금만 더 써도 크게 바뀐다.
const RUN_OUT_MIN_USED: f64 = 50.0;
/// 초기화되기 직전에 바닥나는 것은 알려도 할 일이 없다. 한도 기간을 이만큼으로 나눈 시간보다 일찍 바닥날 때만 알린다.
const RUN_OUT_MARGIN: i64 = 20;
/// 5시간 한도의 20분의 1. 기간을 모르는 한도에도 쓴다.
const RUN_OUT_MIN_MARGIN_SECS: i64 = 15 * 60;
/// 로그인이 풀린 것처럼 사용자가 할 일이 있는 상태는 이만큼 이어지면 알린다. 계정을 바꾸는 중일 수 있어 바로 알리지 않는다.
const STOPPED_SECS: i64 = 30 * 60;
/// 일시적인 실패는 스스로 풀릴 때가 많다. 인터넷이 잠깐 끊긴 것으로 알리지 않는다.
const STOPPED_ERROR_SECS: i64 = 3 * 60 * 60;
/// 이보다 오래 값을 보지 못한 도구는 이제 쓰지 않는 것으로 본다.
const UNUSED_SECS: i64 = 30 * DAY_SECS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    pub provider: String,
    /// 도구 전체에 관한 알림이면 없다.
    pub window: Option<UsageWindow>,
    pub kind: AlertKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    /// 임계값을 넘었다. 넘어선 임계값 가운데 가장 높은 것.
    Over(u32),
    /// 한도가 초기화됐다. 그 전까지 쓴 비율과 예정됐던 시각.
    Reset { before: u32, at: Option<i64> },
    /// 많이 남은 한도가 하루 안에 초기화된다.
    ResetsSoon,
    /// 이 속도면 초기화되기 전에 다 쓴다. 다 쓸 것 같은 시각.
    RunsOut { at: i64 },
    /// 전에는 읽던 도구의 값을 한동안 읽지 못했다.
    Stopped(Reason),
}

/// 무엇을 알릴지.
#[derive(Debug, Clone)]
pub(crate) struct Rules {
    thresholds: Vec<u32>,
    reset: ResetAlerts,
    early: bool,
    run_out: bool,
    stopped: bool,
}

impl Rules {
    pub fn new(settings: &Settings) -> Self {
        Self {
            thresholds: settings.alert_percents.clone(),
            reset: settings.reset_alerts,
            early: settings.early_reset_alerts,
            run_out: settings.run_out_alerts,
            stopped: settings.stopped_alerts,
        }
    }
}

/// 마지막으로 알린 임계값과 그때의 리셋 시각.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Sent {
    threshold: u32,
    resets_at: Option<i64>,
}

/// 이번 기간에 가장 많이 쓴 비율과 알려진 리셋 시각.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Period {
    used: u32,
    resets_at: Option<i64>,
}

/// 앱을 다시 켜도 같은 알림을 반복하지 않고, 꺼져 있는 동안 초기화된 것도 알 수 있게 파일에 남긴다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    #[serde(default)]
    periods: BTreeMap<String, Period>,
    /// 도구마다 마지막으로 본 값의 측정 시각.
    #[serde(default)]
    seen: BTreeMap<String, i64>,
    /// 하루 전에 알린 한도와 그 리셋 시각.
    #[serde(default)]
    early: BTreeMap<String, i64>,
    /// 바닥날 것 같다고 알린 한도와 그 리셋 시각.
    #[serde(default)]
    run_out: BTreeMap<String, i64>,
    /// 조회가 멈췄다고 알린 도구. 다시 읽으면 지운다.
    #[serde(default)]
    stopped: BTreeSet<String>,
    /// 휴대폰 알림을 마지막으로 맡긴 한도와 그 시각.
    #[serde(default)]
    phone: BTreeMap<String, i64>,
    /// 0.3.0까지는 다 쓴 한도만 적었다. 읽은 뒤 `periods`로 옮긴다.
    #[serde(default, skip_serializing)]
    exhausted: BTreeMap<String, Option<i64>>,
    /// 처음 버전의 파일은 이것만 최상위에 두었다.
    #[serde(flatten)]
    sent: BTreeMap<String, Sent>,
}

/// 도구를 읽지 못하고 지난 시간(초). 컴퓨터가 잠든 시간은 넣지 않는다.
#[derive(Default)]
pub(crate) struct Failing {
    pub total: i64,
    /// 그 가운데 로그인처럼 사용자가 할 일이 있는 상태로 마지막까지 이어진 시간.
    pub to_do: i64,
}

pub(crate) struct Alerts {
    path: PathBuf,
    record: Record,
    /// 지금 읽지 못하는 도구.
    pub(crate) failing: BTreeMap<String, Failing>,
    checked_at: i64,
}

impl Alerts {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("alerts.json");
        let mut record: Record = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        for (key, resets_at) in std::mem::take(&mut record.exhausted) {
            let used = 100;
            record
                .periods
                .entry(key)
                .or_insert(Period { used, resets_at });
        }
        Self {
            path,
            record,
            failing: BTreeMap::new(),
            checked_at: 0,
        }
    }

    /// 새로 알릴 것을 골라 알린 것으로 기록한다. `exhausts_at`은 도구와 한도의 ID를 받아 다 쓸 것 같은 시각을 돌려준다.
    pub fn check(
        &mut self,
        snapshots: &[UsageSnapshot],
        exhausts_at: impl Fn(&str, &str) -> Option<i64>,
        rules: &Rules,
        now: i64,
    ) -> Vec<Alert> {
        let before = self.record.clone();
        // 로그아웃한 뒤에는 다른 계정으로 로그인할 수 있다. 그 계정의 낮은 사용률은 초기화된 것이 아니다.
        for snapshot in snapshots {
            if snapshot.reason == Some(Reason::NotSignedIn) {
                let prefix = format!("{}/", snapshot.provider);
                let periods = &mut self.record.periods;
                let count = periods.len();
                periods.retain(|key, _| !key.starts_with(&prefix));
                if periods.len() < count {
                    log::write(format_args!(
                        "{} 로그아웃해 지난 사용률을 잊음",
                        snapshot.provider
                    ));
                }
            }
        }
        // 다시 켜면 조회하기 전에 파일에 남은 옛 값이 먼저 보인다. 이것으로 판단하면 이미 알린 것을 또 알린다.
        // 시계를 되돌렸다면 기록한 시각이 미래일 수 있다.
        let is_new = |snapshot: &UsageSnapshot| {
            let seen = before.seen.get(&snapshot.provider);
            !seen.is_some_and(|seen| *seen <= now && snapshot.observed_at < Some(*seen))
        };
        for snapshot in snapshots.iter().filter(|s| s.status == Status::Ok) {
            if is_new(snapshot) {
                let observed_at = snapshot.observed_at.unwrap_or(now);
                self.record
                    .seen
                    .insert(snapshot.provider.clone(), observed_at);
            }
        }
        let mut alerts = Vec::new();
        for (snapshot, window) in measured(snapshots).filter(|(snapshot, _)| is_new(snapshot)) {
            let over = self.crossed(&snapshot.provider, window, &rules.thresholds);
            let reset = self
                .reset(snapshot, window, now)
                .filter(|period| is_worth_telling(period.used, rules.reset));
            let soon = rules.early && self.resets_soon(snapshot, window, now);
            let run_out = rules
                .run_out
                .then(|| self.runs_out(snapshot, window, &exhausts_at, now))
                .flatten();
            // 바닥날 것 같다는 알림에는 사용률과 초기화 시각도 있다. 함께 나올 알림을 따로 띄우지 않는다.
            let alone = run_out.is_none();
            let kinds = [
                run_out.map(|at| AlertKind::RunsOut { at }),
                over.filter(|_| alone).map(AlertKind::Over),
                reset.map(|Period { used, resets_at }| AlertKind::Reset {
                    before: used,
                    at: resets_at,
                }),
                (soon && alone).then_some(AlertKind::ResetsSoon),
            ];
            alerts.extend(kinds.into_iter().flatten().map(|kind| Alert {
                provider: snapshot.provider.clone(),
                window: Some(window.clone()),
                kind,
            }));
        }
        self.save_if_changed(&before);
        alerts
    }

    /// 전에는 읽던 도구를 한동안 읽지 못했으면 한 번 알린다. 상태가 그대로여도 시간이 흘러야 알 수 있으므로 매초 부른다.
    /// `interval`은 사용자가 고른 조회 간격이다.
    pub fn check_stopped(
        &mut self,
        snapshots: &[UsageSnapshot],
        rules: &Rules,
        interval: i64,
        now: i64,
    ) -> Vec<Alert> {
        // 깨어난 직후에는 인터넷이 아직 연결되지 않아 실패하곤 한다. 잠든 시간까지 세면 그때 바로 알리게 된다.
        let passed = now - self.checked_at;
        let passed = if (0..=WAKE_GAP_SECS).contains(&passed) {
            passed
        } else {
            0
        };
        self.checked_at = now;
        self.failing
            .retain(|id, _| snapshots.iter().any(|snapshot| snapshot.provider == *id));

        let mut alerts = Vec::new();
        for snapshot in snapshots {
            let id = &snapshot.provider;
            if snapshot.status == Status::Ok || snapshot.reason == Some(Reason::NoDataYet) {
                self.failing.remove(id);
                if self.record.stopped.contains(id) {
                    let before = self.record.clone();
                    self.record.stopped.remove(id);
                    self.save_if_changed(&before);
                }
                continue;
            }
            let Some(reason) = snapshot.reason else {
                continue;
            };
            // 오래된 값은 보통 다음 조회까지만 보인다. 계속 오래됐으면 statusline의 옛 값이 조회 실패를 가리고 있는 것이다.
            let failing = self.failing.entry(id.clone()).or_default();
            failing.total += passed;
            failing.to_do = match snapshot.status {
                Status::Unavailable => failing.to_do + passed,
                _ => 0,
            };
            let [total, to_do] =
                [STOPPED_ERROR_SECS, STOPPED_SECS].map(|wait| wait.max(two_queries(id, interval)));
            let long_enough = failing.total >= total || failing.to_do >= to_do;
            let seen = self.record.seen.get(id);
            let in_use = seen.is_some_and(|seen| now - seen <= UNUSED_SECS);
            if !rules.stopped || !long_enough || !in_use || self.record.stopped.contains(id) {
                continue;
            }
            let before = self.record.clone();
            self.record.stopped.insert(id.clone());
            self.save_if_changed(&before);
            alerts.push(Alert {
                provider: id.clone(),
                window: None,
                kind: AlertKind::Stopped(reason),
            });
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

    /// 한도가 초기화되어 그 도구를 새로 쓸 수 있게 됐으면 지난 기간의 기록.
    fn reset(
        &mut self,
        snapshot: &UsageSnapshot,
        window: &UsageWindow,
        now: i64,
    ) -> Option<Period> {
        if !is_tool(snapshot) {
            return None;
        }
        let used = window.used_percent?;
        let current = Period {
            used: rounded(used),
            resets_at: window.resets_at,
        };
        let key = key(snapshot, window);
        let Some(last) = self.record.periods.get(&key).copied() else {
            self.record.periods.insert(key, current);
            return None;
        };
        let same = same_period(last.resets_at, window.resets_at);
        // 리셋 시각이 그대로면 한도가 늘어난 것이다. 다 써서 막혔던 한도만 다시 쓸 수 있게 됐다고 알린다.
        let raised = same && last.resets_at.is_some() && window.resets_at.is_some();
        // 리셋 시각만 바뀌고 사용률은 조금 줄 때도 있으므로, 예정된 시각이 지났어도 크게 줄었을 때만 초기화로 본다.
        let dropped = (!raised || last.used >= 100) && used < f64::from(last.used) / 2.0;
        if used < f64::from(last.used) / 2.0 || (!same && current.used < last.used) {
            // 잘못 알렸거나 알리지 않은 까닭을 나중에 찾을 때 가장 필요한 값이다.
            let verdict = if dropped {
                "초기화"
            } else {
                "초기화 아님"
            };
            let (from, to) = (log::time(last.resets_at), log::time(window.resets_at));
            let (before, after) = (last.used, current.used);
            let text = format!("사용 {before}% → {after}%, 리셋 {from} → {to}, {verdict}");
            log::change(&key, text);
        }
        if same && !dropped {
            let period = Period {
                used: last.used.max(current.used),
                resets_at: window.resets_at.or(last.resets_at),
            };
            self.record.periods.insert(key, period);
            return None;
        }
        self.record.periods.insert(key, current);
        let old_news = last.resets_at.is_some_and(|at| now - at > OLD_NEWS_SECS);
        (dropped && !old_news && !blockers(snapshot, window).any(|_| true)).then_some(last)
    }

    /// 많이 남은 긴 한도가 하루 안에 초기화되는지. 한 기간에 한 번만 `true`.
    fn resets_soon(&mut self, snapshot: &UsageSnapshot, window: &UsageWindow, now: i64) -> bool {
        let is_long = |window: &UsageWindow| {
            window
                .window_minutes
                .is_some_and(|minutes| minutes >= EARLY_WINDOW_MINUTES)
        };
        // 모델별 한도는 전체 한도와 함께 초기화되므로 전체 한도가 있으면 그것만 알린다.
        let is_part = window.group.is_some()
            && snapshot
                .windows
                .iter()
                .any(|other| other.group.is_none() && is_long(other));
        if !is_tool(snapshot) || !is_long(window) || is_part {
            return false;
        }
        let (Some(used), Some(resets_at)) = (window.used_percent, window.resets_at) else {
            return false;
        };
        let key = key(snapshot, window);
        let told = self.record.early.get(&key).copied();
        if used > EARLY_MAX_USED
            || !(1..=DAY_SECS).contains(&(resets_at - now))
            || (told.is_some() && same_period(told, Some(resets_at)))
        {
            return false;
        }
        self.record.early.insert(key, resets_at);
        true
    }

    /// 초기화되기 한참 전에 다 쓸 것 같으면 그 시각. 한 기간에 한 번만 돌려준다.
    fn runs_out(
        &mut self,
        snapshot: &UsageSnapshot,
        window: &UsageWindow,
        exhausts_at: impl Fn(&str, &str) -> Option<i64>,
        now: i64,
    ) -> Option<i64> {
        let resets_at = window.resets_at?;
        let key = key(snapshot, window);
        let told = self.record.run_out.get(&key).copied();
        if !is_tool(snapshot)
            || !(RUN_OUT_MIN_USED..100.0).contains(&window.used_percent?)
            || (told.is_some() && same_period(told, Some(resets_at)))
            // 다른 한도에 막혀 있으면 이 속도로 계속 쓸 수 없다.
            || blockers(snapshot, window).any(|_| true)
        {
            return None;
        }
        let margin = window
            .window_minutes
            .map_or(0, |minutes| i64::from(minutes) * 60 / RUN_OUT_MARGIN);
        let latest = resets_at - margin.max(RUN_OUT_MIN_MARGIN_SECS);
        let at = exhausts_at(&snapshot.provider, &window.id)
            // 측정한 지 조금 지난 값으로 예상하면 이미 지난 시각이 나오기도 한다.
            .filter(|at| *at > now && *at <= latest)?;
        self.record.run_out.insert(key, resets_at);
        Some(at)
    }

    /// 휴대폰 알림을 새로 맡겨야 하는 한도와 시각. 맡기고 나면 `scheduled`를 불러야 반복하지 않는다.
    ///
    /// 맡긴 알림은 취소할 수 없다. 이미 알릴 만큼 쓴 한도만 맡기고, 맡긴 시각이 지나기 전에는 같은 한도를 또 맡기지 않는다.
    pub fn to_schedule(
        &self,
        snapshots: &[UsageSnapshot],
        rules: &Rules,
        now: i64,
    ) -> Vec<(String, i64)> {
        let mut found: Vec<(String, i64)> = Vec::new();
        for (snapshot, window) in measured(snapshots).filter(|(snapshot, _)| is_tool(snapshot)) {
            let (Some(used), Some(at)) = (window.used_percent, window.resets_at) else {
                continue;
            };
            // 다른 한도에 더 늦게까지 막히면 초기화돼도 쓸 수 없다.
            let blocked = blockers(snapshot, window)
                .any(|other| other.resets_at.is_none_or(|other| other > at));
            let key = key(snapshot, window);
            let waiting = self.record.phone.get(&key).is_some_and(|at| *at > now);
            // 문구에 도구 이름이 없으므로 함께 초기화되는 한도는 하나만 알리면 된다.
            let repeated = found
                .iter()
                .any(|(_, other)| same_period(Some(*other), Some(at)));
            if is_worth_telling(rounded(used), rules.reset)
                && ntfy::can_schedule(at, now)
                && !blocked
                && !waiting
                && !repeated
                && !self.is_scheduled(at)
            {
                found.push((key, at));
            }
        }
        found
    }

    /// 어떤 한도로든 그 시각에 알림을 맡겨 두었는지.
    pub fn is_scheduled(&self, at: i64) -> bool {
        let mut times = self.record.phone.values();
        times.any(|time| same_period(Some(*time), Some(at)))
    }

    pub fn scheduled(&mut self, key: String, at: i64) {
        let before = self.record.clone();
        self.record.phone.insert(key, at);
        self.save_if_changed(&before);
    }

    fn save_if_changed(&self, before: &Record) {
        if self.record == *before {
            return;
        }
        let result = serde_json::to_vec(&self.record)
            .map_err(io::Error::from)
            .and_then(|text| file::replace(&self.path, &text));
        if let Err(error) = result {
            // 조회할 때마다 저장하므로 같은 실패가 되풀이된다.
            log::change("알림 기록을 저장하지 못함", error);
        }
    }
}

/// 지금 값을 믿을 수 있는 한도.
fn measured(snapshots: &[UsageSnapshot]) -> impl Iterator<Item = (&UsageSnapshot, &UsageWindow)> {
    snapshots
        .iter()
        .filter(|snapshot| snapshot.status == Status::Ok)
        .flat_map(|snapshot| {
            snapshot
                .windows
                .iter()
                .map(move |window| (snapshot, window))
        })
        .filter(|(_, window)| !window.disabled)
}

/// 두 번은 조회했을 시간. 도구가 스스로 업데이트하는 동안에는 잠깐 사라지므로 한 번 실패한 것으로는 알리지 않는다.
fn two_queries(provider: &str, interval: i64) -> i64 {
    let interval =
        Provider::from_id(provider).map_or(interval, |provider| interval_for(provider, interval));
    2 * interval + WAKE_GAP_SECS
}

/// 월 예산은 사용자가 정한 금액이라 다 써도 막히지 않고, 초기화돼도 새로 생기는 것이 없다.
fn is_tool(snapshot: &UsageSnapshot) -> bool {
    Provider::from_id(&snapshot.provider).is_some_and(|provider| !provider.is_api())
}

fn is_worth_telling(used: u32, alerts: ResetAlerts) -> bool {
    alerts.min_used().is_some_and(|from| used >= from)
}

fn key(snapshot: &UsageSnapshot, window: &UsageWindow) -> String {
    format!("{}/{}", snapshot.provider, window.id)
}

/// 화면에 보이는 정수 비율.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn rounded(used: f64) -> u32 {
    used.round().clamp(0.0, f64::from(u32::MAX)) as u32
}

/// 다 써서 이 한도까지 쓸 수 없게 막는 다른 한도. 모델별 한도는 다른 모델을 막지 않는다.
fn blockers<'a>(
    snapshot: &'a UsageSnapshot,
    window: &'a UsageWindow,
) -> impl Iterator<Item = &'a UsageWindow> {
    snapshot.windows.iter().filter(|other| {
        other.id != window.id
            && !other.disabled
            && other.used_percent.is_some_and(|used| rounded(used) >= 100)
            && (other.group.is_none() || other.group == window.group)
    })
}

pub(crate) fn same_period(a: Option<i64>, b: Option<i64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (a - b).abs() <= SAME_PERIOD_SECS,
        // 리셋 시각을 모르면 사용률이 내려갈 때까지 같은 주기로 본다.
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::DEFAULT_INTERVAL_SECS;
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

    fn rules(reset: ResetAlerts) -> Rules {
        Rules {
            thresholds: Vec::new(),
            reset,
            early: false,
            run_out: false,
            stopped: false,
        }
    }

    /// 예측할 만한 이력이 없다.
    fn no_forecast(_: &str, _: &str) -> Option<i64> {
        None
    }

    fn sent(alerts: &mut Alerts, used: f64, resets_at: Option<i64>) -> Vec<u32> {
        let rules = Rules {
            thresholds: vec![80, 95],
            ..rules(ResetAlerts::Off)
        };
        let found = alerts.check(&[snapshot(used, resets_at)], no_forecast, &rules, T);
        let over = |alert: Alert| match alert.kind {
            AlertKind::Over(threshold) => threshold,
            other => panic!("꺼 둔 알림이 나옴: {other:?}"),
        };
        found.into_iter().map(over).collect()
    }

    /// 초기화됐다고 알린 한도와 그 전까지 쓴 비율.
    fn reset_with(
        alerts: &mut Alerts,
        snapshot: UsageSnapshot,
        from: ResetAlerts,
    ) -> Vec<(String, u32)> {
        let now = snapshot.observed_at.unwrap();
        let found = alerts.check(&[snapshot], no_forecast, &rules(from), now);
        let reset = |alert: Alert| match alert.kind {
            AlertKind::Reset { before, .. } => (alert.window.unwrap().id, before),
            other => panic!("꺼 둔 알림이 나옴: {other:?}"),
        };
        found.into_iter().map(reset).collect()
    }

    /// 다 쓴 한도만 알리도록 했을 때 초기화됐다고 알린 한도.
    fn refilled(alerts: &mut Alerts, snapshot: UsageSnapshot) -> Vec<String> {
        let found = reset_with(alerts, snapshot, ResetAlerts::UsedUp);
        found.into_iter().map(|(id, _)| id).collect()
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
        let rules = Rules {
            thresholds: vec![80],
            ..rules(ResetAlerts::All)
        };
        let old = snapshot(99.0, None).at(T + 3600, DEFAULT_INTERVAL_SECS);
        let failed = UsageSnapshot {
            status: Status::Error,
            reason: Some(Reason::PollFailed),
            ..snapshot(99.0, None)
        };
        assert!(
            alerts
                .check(&[old, failed], no_forecast, &rules, T)
                .is_empty()
        );
        assert!(alerts.record.periods.is_empty());
    }

    #[test]
    fn a_used_up_limit_tells_once_when_it_refills() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        let (period, next) = (Some(T + 3600), Some(T + 3600 + 5 * 3600));
        let none = [""; 0];
        assert_eq!(refilled(&mut alerts, snapshot(97.0, period)), none);
        assert_eq!(refilled(&mut alerts, snapshot(3.0, next)), none); // 다 쓰지 않았다

        let mut alerts = Alerts::load(tempfile::tempdir().unwrap().path());
        assert_eq!(refilled(&mut alerts, snapshot(99.6, period)), none);
        assert_eq!(refilled(&mut alerts, snapshot(99.0, period)), none); // 같은 기간의 흔들림

        let mut alerts = Alerts::load(dir.path());
        assert_eq!(refilled(&mut alerts, snapshot(100.0, next)), none); // 시각만 밀렸다
        let next = Some(T + 3600 + 10 * 3600);
        assert_eq!(refilled(&mut alerts, snapshot(2.0, next)), ["five_hour"]);
        assert_eq!(refilled(&mut alerts, snapshot(3.0, next)), none);

        // 쓰기 시작하기 전에는 리셋 시각을 알려주지 않는 도구가 있다.
        assert_eq!(refilled(&mut alerts, snapshot(100.0, period)), none);
        assert_eq!(refilled(&mut alerts, snapshot(0.0, None)), ["five_hour"]);
    }

    #[test]
    fn the_chosen_level_decides_which_resets_are_told() {
        let (period, next) = (Some(T + 3600), Some(T + 3600 + 5 * 3600));
        let told = |used, from| {
            let dir = tempfile::tempdir().unwrap();
            let mut alerts = Alerts::load(dir.path());
            assert_eq!(reset_with(&mut alerts, snapshot(used, period), from), []);
            // 같은 기간에 조금 내려가도 가장 많이 쓴 비율을 기억한다.
            let less = snapshot(used - 1.0, period);
            assert_eq!(reset_with(&mut alerts, less, from), []);
            let found = reset_with(&mut alerts, snapshot(0.0, next), from);
            found.first().map(|(_, before)| *before)
        };
        assert_eq!(told(100.0, ResetAlerts::Off), None);
        assert_eq!(told(84.0, ResetAlerts::UsedUp), None);
        assert_eq!(told(84.0, ResetAlerts::High), Some(84));
        assert_eq!(told(79.0, ResetAlerts::High), None);
        assert_eq!(told(5.0, ResetAlerts::All), Some(5));
    }

    #[test]
    fn a_raised_limit_is_not_a_reset() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        let period = Some(T + 3600);
        let from = ResetAlerts::High;
        assert_eq!(reset_with(&mut alerts, snapshot(84.0, period), from), []);
        assert_eq!(reset_with(&mut alerts, snapshot(41.0, period), from), []);
        // 리셋 시각을 알려주지 않으면 크게 줄었을 때만 초기화로 본다.
        assert_eq!(reset_with(&mut alerts, snapshot(80.0, None), from), []);
        let told = reset_with(&mut alerts, snapshot(3.0, None), from);
        assert_eq!(told, [("five_hour".to_owned(), 84)]);
    }

    #[test]
    fn a_small_drop_is_not_a_reset_even_after_the_reset_time() {
        let (period, next) = (Some(T - 60), Some(T + 90 * 3600));
        for (before, after, resets_at) in [
            (85.0, 84.0, next),
            (85.0, 43.0, next),
            (100.0, 60.0, next),
            (100.0, 60.0, period),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let mut alerts = Alerts::load(dir.path());
            let all = ResetAlerts::All;
            assert_eq!(reset_with(&mut alerts, snapshot(before, period), all), []);
            let told = reset_with(&mut alerts, snapshot(after, resets_at), all);
            assert_eq!(told, [], "{before}% -> {after}%");
        }
    }

    #[test]
    fn half_is_compared_before_rounding() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        let none = [""; 0];
        let period = Some(T + 3600);
        assert_eq!(refilled(&mut alerts, snapshot(100.0, period)), none);
        assert_eq!(refilled(&mut alerts, snapshot(50.0, period)), none);
        assert_eq!(refilled(&mut alerts, snapshot(49.9, period)), ["five_hour"]);
    }

    #[test]
    fn another_account_after_signing_out_is_not_a_reset() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        let high = ResetAlerts::High;
        let first = snapshot(85.0, Some(T + 9000));
        assert_eq!(reset_with(&mut alerts, first, high), []);
        let signed_out =
            UsageSnapshot::failed(Provider::ClaudeCode, Source::Cli, Reason::NotSignedIn);
        assert_eq!(
            alerts.check(&[signed_out], no_forecast, &rules(high), T),
            []
        );
        let other = snapshot(3.0, Some(T + 90_000));
        assert_eq!(reset_with(&mut alerts, other, high), []);
    }

    #[test]
    fn an_older_value_shown_first_after_a_restart_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let at = |observed_at, used, resets_at| UsageSnapshot {
            observed_at: Some(observed_at),
            ..snapshot(used, Some(resets_at))
        };
        let all = Rules {
            thresholds: vec![80, 95],
            ..rules(ResetAlerts::High)
        };
        let latest = [at(T + 600, 84.0, T + 9000)];
        let mut alerts = Alerts::load(dir.path());
        assert_eq!(alerts.check(&latest, no_forecast, &all, T + 600).len(), 1);

        // 같은 기간의 옛 값과, 기간이 다른 옛 값.
        for old in [at(T, 30.0, T + 9000), at(T, 2.0, T + 27_000)] {
            let mut alerts = Alerts::load(dir.path());
            assert_eq!(alerts.check(&[old], no_forecast, &all, T + 900), []);
            assert_eq!(alerts.check(&latest, no_forecast, &all, T + 901), []);
        }
        // 시계를 되돌린 뒤에도 다시 알린다.
        let mut alerts = Alerts::load(dir.path());
        let earlier = [at(T - 9000, 96.0, T)];
        assert_eq!(alerts.check(&earlier, no_forecast, &all, T - 9000).len(), 1);
    }

    #[test]
    fn a_reset_time_that_keeps_moving_is_not_a_reset() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        for step in 0..10 {
            let used = 90.0 - f64::from(step);
            let sliding = snapshot(used, Some(T + 18_000 + i64::from(step) * 300));
            assert_eq!(reset_with(&mut alerts, sliding, ResetAlerts::All), []);
        }
        // 예정보다 일찍 초기화되면 크게 준다.
        let early = snapshot(1.0, Some(T + 40_000));
        assert_eq!(reset_with(&mut alerts, early, ResetAlerts::High).len(), 1);
    }

    #[test]
    fn a_weekly_limit_with_plenty_left_is_told_once_a_day_before() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        let week = T + 3 * DAY_SECS;
        let mut soon = |used: f64, now: i64| {
            let mut snapshot = three(now, [10.0, used, 20.0], now + 3600);
            for window in &mut snapshot.windows[1..] {
                window.window_minutes = Some(10_080);
            }
            let rules = Rules {
                early: true,
                ..rules(ResetAlerts::Off)
            };
            let found = alerts.check(&[snapshot], no_forecast, &rules, now);
            assert!(found.iter().all(|a| a.kind == AlertKind::ResetsSoon));
            let ids: Vec<_> = found
                .into_iter()
                .map(|alert| alert.window.unwrap().id)
                .collect();
            ids
        };
        let none = [""; 0];
        assert_eq!(soon(38.0, week - DAY_SECS - 60), none);
        assert_eq!(soon(71.0, week - DAY_SECS + 60), none);
        assert_eq!(soon(38.0, week - DAY_SECS + 120), ["seven_day"]);
        assert_eq!(soon(39.0, week - 3600), none);
    }

    #[test]
    fn a_phone_message_is_scheduled_once_and_only_when_the_tool_is_usable_then() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        let reset = T + 3600;
        let week = T + 3 * DAY_SECS;
        let high = rules(ResetAlerts::High);
        let at = |alerts: &Alerts, used, now| -> Vec<i64> {
            let found = alerts.to_schedule(&[three(now, used, reset)], &high, now);
            found.into_iter().map(|(_, at)| at).collect()
        };
        assert_eq!(at(&alerts, [79.0, 10.0, 10.0], T), [0; 0]);
        assert_eq!(at(&alerts, [84.0, 10.0, 10.0], T), [reset]);
        // 7일 한도를 다 썼으면 5시간 한도가 초기화돼도 쓸 수 없다. 7일은 아직 맡길 수 없을 만큼 멀다.
        assert_eq!(at(&alerts, [84.0, 100.0, 10.0], T), [0; 0]);
        // 함께 초기화되는 전체 한도와 모델별 한도는 한 번만 알린다.
        assert_eq!(at(&alerts, [0.0, 90.0, 95.0], T + DAY_SECS), [week]);

        alerts.scheduled("claude-code/five_hour".into(), reset);
        let alerts = Alerts::load(dir.path());
        assert!(alerts.is_scheduled(reset + 1));
        assert!(!alerts.is_scheduled(reset + 3600));
        assert_eq!(at(&alerts, [96.0, 10.0, 10.0], T + 60), [0; 0]);
        // 리셋 시각이 밀려도 맡긴 시각이 지나기 전에는 또 맡기지 않는다.
        let moved = |now| {
            let snapshot = three(now, [96.0, 10.0, 10.0], reset + 1800);
            alerts.to_schedule(&[snapshot], &high, now)
        };
        assert!(moved(T + 60).is_empty());
        let next = ("claude-code/five_hour".to_owned(), reset + 1800);
        assert_eq!(moved(reset + 1), [next]);
        let off = rules(ResetAlerts::Off);
        let used_up = [three(T, [100.0, 10.0, 10.0], reset + 3600)];
        assert!(alerts.to_schedule(&used_up, &off, T).is_empty());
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

    #[test]
    fn a_limit_used_up_before_the_update_is_still_told() {
        let dir = tempfile::tempdir().unwrap();
        let old = format!(
            r#"{{"exhausted":{{"claude-code/five_hour":{T}}},"claude-code/five_hour":{{"threshold":95,"resets_at":{T}}}}}"#
        );
        fs::write(dir.path().join("alerts.json"), old).unwrap();
        let mut alerts = Alerts::load(dir.path());
        let next = snapshot(2.0, Some(T + 5 * 3600));
        assert_eq!(refilled(&mut alerts, next), ["five_hour"]);
    }

    /// `at`에 다 쓸 것 같을 때 나온 알림.
    fn run_out(alerts: &mut Alerts, snapshot: &UsageSnapshot, at: i64) -> Vec<AlertKind> {
        let rules = Rules {
            thresholds: vec![80],
            early: true,
            run_out: true,
            ..rules(ResetAlerts::Off)
        };
        let found = alerts.check(std::slice::from_ref(snapshot), |_, _| Some(at), &rules, T);
        found.into_iter().map(|alert| alert.kind).collect()
    }

    #[test]
    fn running_out_before_the_reset_is_told_once_per_period() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        let reset = T + 2 * 3600;
        let at = T + 3600;
        let runs_out = [AlertKind::RunsOut { at }];
        assert_eq!(run_out(&mut alerts, &snapshot(49.0, Some(reset)), at), []);
        // 초기화되기 15분 전부터는 알려도 소용이 없다.
        let late = reset - 14 * 60;
        assert_eq!(run_out(&mut alerts, &snapshot(60.0, Some(reset)), late), []);
        assert_eq!(run_out(&mut alerts, &snapshot(60.0, None), at), []);
        assert_eq!(
            run_out(&mut alerts, &snapshot(60.0, Some(reset)), at),
            runs_out
        );

        let mut alerts = Alerts::load(dir.path());
        assert_eq!(
            run_out(&mut alerts, &snapshot(70.0, Some(reset + 5)), at),
            []
        );
        let over = [AlertKind::Over(80)];
        assert_eq!(run_out(&mut alerts, &snapshot(80.0, Some(reset)), at), over);
        // 새 기간에 한 번에 임계값까지 넘었으면 알림 하나로 충분하다.
        let next = snapshot(85.0, Some(reset + 5 * 3600));
        assert_eq!(run_out(&mut alerts, &next, at), runs_out);
        assert_eq!(run_out(&mut alerts, &next, at), []);
    }

    #[test]
    fn a_time_already_past_is_not_a_forecast() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        let late = snapshot(99.0, Some(T + 7200));
        assert_eq!(run_out(&mut alerts, &late, T), [AlertKind::Over(80)]);
        let at = T + 60;
        assert_eq!(run_out(&mut alerts, &late, at), [AlertKind::RunsOut { at }]);
    }

    #[test]
    fn a_long_limit_needs_to_run_out_much_earlier() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        let reset = T + 20 * 3600;
        let mut week = snapshot(60.0, Some(reset));
        week.windows[0].window_minutes = Some(7 * 24 * 60);
        // 곧 초기화된다는 알림만 나온다.
        let soon = [AlertKind::ResetsSoon];
        assert_eq!(run_out(&mut alerts, &week, reset - 8 * 3600), soon);
        // "많이 남았는데 곧 초기화된다"와 "바닥날 것 같다"를 함께 보내면 헷갈린다.
        let at = reset - 9 * 3600;
        let mut alerts = Alerts::load(tempfile::tempdir().unwrap().path());
        assert_eq!(run_out(&mut alerts, &week, at), [AlertKind::RunsOut { at }]);
    }

    #[test]
    fn running_out_is_not_told_while_blocked_or_for_a_budget() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = Alerts::load(dir.path());
        let at = T + 600;
        let blocked = three(T, [60.0, 100.0, 0.0], T + 7200);
        assert_eq!(run_out(&mut alerts, &blocked, at), [AlertKind::Over(80)]);
        let budget = UsageSnapshot {
            provider: Provider::OpenAiApi.id().into(),
            ..snapshot(60.0, Some(T + 7200))
        };
        assert_eq!(run_out(&mut alerts, &budget, at), []);
    }

    fn failing(reason: Reason) -> UsageSnapshot {
        UsageSnapshot::failed(Provider::ClaudeCode, Source::Cli, reason)
    }

    /// 1초마다 확인하면서 `secs`초를 보내는 동안 나온 알림과 그때까지 걸린 시간.
    fn watch(
        alerts: &mut Alerts,
        snapshot: &UsageSnapshot,
        from: i64,
        secs: i64,
    ) -> Vec<(i64, AlertKind)> {
        let rules = Rules {
            stopped: true,
            ..rules(ResetAlerts::Off)
        };
        let shown = std::slice::from_ref(snapshot);
        (0..=secs)
            .flat_map(|passed| {
                let interval = DEFAULT_INTERVAL_SECS;
                let found = alerts.check_stopped(shown, &rules, interval, from + passed);
                found.into_iter().map(move |alert| (passed, alert.kind))
            })
            .collect()
    }

    /// 한 번 값을 읽은 뒤의 상태.
    fn used_before(dir: &Path) -> Alerts {
        let mut alerts = Alerts::load(dir);
        assert_eq!(
            alerts.check(
                &[snapshot(10.0, None)],
                no_forecast,
                &rules(ResetAlerts::Off),
                T
            ),
            []
        );
        alerts
    }

    #[test]
    fn a_tool_that_stopped_reading_is_told_once_until_it_works_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = used_before(dir.path());
        let signed_out = failing(Reason::NotSignedIn);
        let stopped = AlertKind::Stopped(Reason::NotSignedIn);
        let told = watch(&mut alerts, &signed_out, T, 2 * 3600);
        assert_eq!(told, [(STOPPED_SECS, stopped)]);
        // 다시 켜도, 이유가 바뀌어도 되풀이하지 않는다.
        let mut alerts = Alerts::load(dir.path());
        let from = T + 2 * 3600;
        let failed = failing(Reason::PollFailed);
        assert_eq!(watch(&mut alerts, &failed, from, 4 * 3600), []);

        let from = from + 4 * 3600;
        assert_eq!(watch(&mut alerts, &snapshot(10.0, None), from, 1), []);
        let told = watch(&mut alerts, &failed, from + 2, 4 * 3600);
        let stopped = AlertKind::Stopped(Reason::PollFailed);
        assert_eq!(told, [(STOPPED_ERROR_SECS - 1, stopped)]);
    }

    #[test]
    fn a_login_lost_during_a_long_failure_is_not_told_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = used_before(dir.path());
        let failed = failing(Reason::PollFailed);
        assert_eq!(watch(&mut alerts, &failed, T, 3600), []);
        let signed_out = failing(Reason::NotSignedIn);
        let from = T + 3600;
        let told = watch(&mut alerts, &signed_out, from, 3600);
        let stopped = AlertKind::Stopped(Reason::NotSignedIn);
        assert_eq!(told, [(STOPPED_SECS, stopped)]);

        // 두 상태를 오가더라도 오래 읽지 못했으면 알린다.
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = used_before(dir.path());
        let told = (0..24).flat_map(|turn| {
            let state = if turn % 2 == 0 { &failed } else { &signed_out };
            watch(&mut alerts, state, T + turn * 600, 599)
        });
        assert_eq!(told.count(), 1);
    }

    #[test]
    fn time_asleep_is_not_counted_as_failing() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = used_before(dir.path());
        let failed = failing(Reason::PollFailed);
        assert_eq!(watch(&mut alerts, &failed, T, 3600), []);
        let awake = T + 12 * 3600;
        let told = watch(&mut alerts, &failed, awake, 3 * 3600);
        let stopped = AlertKind::Stopped(Reason::PollFailed);
        assert_eq!(told, [(STOPPED_ERROR_SECS - 3600, stopped)]);
    }

    #[test]
    fn a_tool_never_used_or_waiting_for_a_value_has_not_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let missing = failing(Reason::NotInstalled);
        let mut never = Alerts::load(dir.path());
        assert_eq!(watch(&mut never, &missing, T, 4 * 3600), []);

        let mut alerts = used_before(dir.path());
        let day = 4 * 3600;
        assert_eq!(watch(&mut alerts, &failing(Reason::NoDataYet), T, day), []);
        let stale = snapshot(10.0, None).at(T + 3600, DEFAULT_INTERVAL_SECS);
        assert_eq!(stale.status, Status::Stale);
        assert_eq!(watch(&mut alerts, &stale, T, 3600), []);
        // 오래전에 지운 도구를 이제 와서 알리지 않는다.
        let later = T + UNUSED_SECS + 1;
        assert_eq!(watch(&mut alerts, &missing, later, day), []);
        assert_eq!(watch(&mut alerts, &missing, T, day).len(), 1);
    }

    #[test]
    fn an_old_pushed_value_does_not_hide_that_queries_keep_failing() {
        let dir = tempfile::tempdir().unwrap();
        let mut alerts = used_before(dir.path());
        let stale = snapshot(10.0, None).at(T + 3600, DEFAULT_INTERVAL_SECS);
        let told = watch(&mut alerts, &stale, T + 3600, 4 * 3600);
        let stopped = AlertKind::Stopped(Reason::SourceIdle);
        assert_eq!(told, [(STOPPED_ERROR_SECS, stopped)]);
    }

    #[test]
    fn one_failed_query_is_not_enough_when_queries_are_far_apart() {
        assert!(two_queries("claude-code", DEFAULT_INTERVAL_SECS) < STOPPED_SECS);
        assert_eq!(two_queries("claude-code", 1800), 3660);
        assert_eq!(two_queries("claude-api", 60), 7260);
    }
}
