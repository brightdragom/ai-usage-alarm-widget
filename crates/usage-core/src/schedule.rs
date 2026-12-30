//! 도구를 언제 다시 조회할지 정한다.

use crate::log;
use crate::provider::Provider;
use crate::snapshot::Status;

pub const DEFAULT_INTERVAL_SECS: i64 = 5 * 60;
pub const MIN_INTERVAL_SECS: i64 = 60;
/// 비용 API의 집계는 몇 시간에 한 번 갱신된다.
const API_INTERVAL_SECS: i64 = 60 * 60;
const MAX_BACKOFF_SECS: i64 = 60 * 60;
/// 사용률이 오르는 동안에는 이만큼 자주 조회한다. 그래도 `MIN_INTERVAL_SECS`보다 자주 하지는 않는다.
const BUSY_FACTOR: i64 = 5;

/// 도구가 새 기간을 반영할 때까지 잠깐 기다린다.
const RESET_GRACE_SECS: i64 = 5;
/// 이만큼 확인이 끊겼다면 절전에서 깨어난 것으로 본다. 확인은 매초 한다.
pub(crate) const WAKE_GAP_SECS: i64 = 60;

#[derive(Debug, Clone, Copy)]
struct Entry {
    provider: Provider,
    enabled: bool,
    running: bool,
    /// 조회하는 동안 설정이 바뀌어 그 결과를 쓸 수 없다.
    outdated: bool,
    due_at: i64,
    failures: u32,
    /// 사용률이 올라 이때까지는 쓰는 중으로 본다.
    busy_until: i64,
}

/// 벽시계 기준으로 동작한다. 절전에서 깨어나면 밀린 횟수와 관계없이 한 번만 조회한다.
#[derive(Debug)]
pub(crate) struct Schedule {
    entries: Vec<Entry>,
    interval: i64,
    last_check: i64,
}

impl Schedule {
    pub fn new(interval_secs: i64) -> Self {
        let entries = Provider::ALL
            .map(|provider| Entry {
                provider,
                enabled: true,
                running: false,
                outdated: false,
                due_at: 0,
                failures: 0,
                busy_until: 0,
            })
            .to_vec();
        Self {
            entries,
            interval: interval_secs.max(MIN_INTERVAL_SECS),
            last_check: 0,
        }
    }

    pub fn set_interval(&mut self, interval_secs: i64, now: i64) {
        self.interval = interval_secs.max(MIN_INTERVAL_SECS);
        for entry in &mut self.entries {
            entry.due_at = entry
                .due_at
                .min(now + interval_for(entry.provider, self.interval));
        }
    }

    /// 사용자가 고른 조회 간격.
    pub fn interval(&self) -> i64 {
        self.interval
    }

    /// 다시 켠 도구는 바로 조회한다.
    pub fn set_enabled(&mut self, enabled: impl Fn(Provider) -> bool) {
        for entry in &mut self.entries {
            let enabled = enabled(entry.provider);
            if enabled && !entry.enabled {
                entry.due_at = 0;
            }
            entry.enabled = enabled;
        }
    }

    /// 지금 조회할 도구를 골라 조회 중으로 표시한다. 끝나면 `finished`를 불러야 다시 고른다.
    pub fn start(&mut self, now: i64) -> Vec<Provider> {
        // 시계가 과거로 바뀌면 예정 시각이 너무 멀어지므로 양쪽 방향을 모두 본다.
        let gap = now - self.last_check;
        if gap.abs() > WAKE_GAP_SECS {
            if self.last_check != 0 {
                log::write(format_args!(
                    "{}분 만에 다시 확인함 (절전이나 시계 변경)",
                    gap / 60
                ));
            }
            self.make_due();
        }
        self.last_check = now;
        self.entries
            .iter_mut()
            .filter(|entry| entry.enabled && !entry.running && entry.due_at <= now)
            .map(|entry| {
                entry.running = true;
                entry.provider
            })
            .collect()
    }

    pub fn make_due(&mut self) {
        for entry in &mut self.entries {
            entry.due_at = 0;
        }
    }

    /// 조회 방법이 바뀐 도구를 바로 다시 조회한다. 조회 중이던 결과는 버린다.
    pub fn restart(&mut self, provider: Provider) {
        for entry in self.entries.iter_mut().filter(|e| e.provider == provider) {
            entry.due_at = 0;
            entry.outdated = entry.running;
        }
    }

    /// 바로 조회하기로 했고 아직 결과가 나오지 않았다. 숨긴 도구는 조회하지 않는다.
    pub fn is_pending(&self, provider: Provider) -> bool {
        self.entries
            .iter()
            .any(|e| e.provider == provider && e.enabled && (e.running || e.due_at == 0))
    }

    /// 사용률이 올랐다. 원래 간격만큼 지나도록 다시 오르지 않을 때까지 더 자주 조회한다.
    pub fn rose(&mut self, provider: Provider, now: i64) {
        let interval = interval_for(provider, self.interval);
        for entry in self.entries.iter_mut().filter(|e| e.provider == provider) {
            entry.busy_until = now + interval;
        }
    }

    /// 조회 결과에 따라 다음 시각을 정한다. 오류가 이어지면 간격을 두 배씩 늘리고,
    /// 그 전에 한도가 리셋되면(`resets_at`) 새 기간의 값을 바로 읽는다.
    /// 조회하는 동안 `restart`가 불렸으면 `false`. 그 결과는 쓰면 안 된다.
    pub fn finished(
        &mut self,
        provider: Provider,
        status: Status,
        resets_at: Option<i64>,
        now: i64,
    ) -> bool {
        let interval = interval_for(provider, self.interval);
        for entry in self.entries.iter_mut().filter(|e| e.provider == provider) {
            entry.running = false;
            if std::mem::take(&mut entry.outdated) {
                entry.failures = 0;
                return false;
            }
            entry.failures = if status == Status::Error {
                entry.failures + 1
            } else {
                0
            };
            let factor = 1_i64 << entry.failures.min(10);
            let wait = if entry.failures == 0 && now < entry.busy_until && !provider.is_api() {
                (interval / BUSY_FACTOR).max(MIN_INTERVAL_SECS)
            } else {
                (interval * factor).min(MAX_BACKOFF_SECS.max(interval))
            };
            let regular = now + wait;
            let after_reset = resets_at
                .filter(|resets_at| *resets_at > now)
                .map(|resets_at| (resets_at + RESET_GRACE_SECS).max(now + MIN_INTERVAL_SECS));
            entry.due_at = after_reset.map_or(regular, |at| at.min(regular));
        }
        true
    }
}

/// 사용자가 고른 간격이 `interval`일 때 그 도구를 실제로 조회하는 간격.
pub(crate) fn interval_for(provider: Provider, interval: i64) -> i64 {
    if provider.is_api() {
        interval.max(API_INTERVAL_SECS)
    } else {
        interval
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_738_420_000;
    const CLAUDE: Provider = Provider::ClaudeCode;

    /// 1초마다 확인하면서 `provider`가 다시 조회될 때까지 걸린 시간을 잰다.
    fn wait(schedule: &mut Schedule, from: i64) -> i64 {
        (0..=2 * MAX_BACKOFF_SECS)
            .find(|wait| schedule.start(from + wait).contains(&CLAUDE))
            .unwrap_or(-1)
    }

    fn started(interval: i64) -> Schedule {
        let mut schedule = Schedule::new(interval);
        assert_eq!(schedule.start(T), Provider::ALL);
        schedule
    }

    #[test]
    fn polls_at_once_then_waits_for_the_interval() {
        let mut schedule = started(300);
        schedule.finished(CLAUDE, Status::Ok, None, T);
        assert_eq!(wait(&mut schedule, T), 300);
    }

    #[test]
    fn slow_poll_is_not_started_twice() {
        let mut schedule = started(60);
        schedule.make_due();
        assert_eq!(wait(&mut schedule, T), -1);
    }

    #[test]
    fn rising_usage_is_polled_more_often_until_it_settles() {
        for (interval, busy) in [(60, 60), (120, 60), (300, 60), (1800, 360)] {
            let mut schedule = started(interval);
            schedule.rose(CLAUDE, T);
            let mut now = T;
            while now < T + interval {
                schedule.finished(CLAUDE, Status::Ok, None, now);
                assert_eq!(wait(&mut schedule, now), busy, "{interval}");
                now += busy;
            }
            schedule.finished(CLAUDE, Status::Ok, None, now);
            assert_eq!(wait(&mut schedule, now), interval);
        }

        // 조회가 실패하면 쓰는 중이어도 간격을 늘린다.
        let mut schedule = started(300);
        schedule.rose(CLAUDE, T);
        schedule.finished(CLAUDE, Status::Error, None, T);
        assert_eq!(wait(&mut schedule, T), 600);
    }

    #[test]
    fn errors_back_off_and_recover() {
        let mut schedule = started(300);
        let mut now = T;
        for (status, expected) in [
            (Status::Error, 600),
            (Status::Error, 1200),
            (Status::Error, 2400),
            (Status::Error, 3600),
            (Status::Error, 3600),
            (Status::Ok, 300),
            (Status::Unavailable, 300),
        ] {
            schedule.finished(CLAUDE, status, None, now);
            let waited = wait(&mut schedule, now);
            assert_eq!(waited, expected);
            now += waited;
        }
    }

    #[test]
    fn interval_has_a_floor_and_shortening_applies_immediately() {
        let mut schedule = started(1);
        schedule.finished(CLAUDE, Status::Ok, None, T);
        assert_eq!(wait(&mut schedule, T), 60);

        let mut schedule = started(1800);
        schedule.finished(CLAUDE, Status::Ok, None, T);
        schedule.set_interval(120, T);
        assert_eq!(wait(&mut schedule, T), 120);
    }

    #[test]
    fn waking_up_or_a_clock_change_polls_once() {
        for jump in [8 * 3600, -86_400] {
            let mut schedule = started(1800);
            for provider in Provider::ALL {
                schedule.finished(provider, Status::Ok, None, T);
            }
            assert!(schedule.start(T + 1).is_empty());
            assert_eq!(schedule.start(T + jump), Provider::ALL);
            assert!(schedule.start(T + jump + 1).is_empty());
        }
    }

    #[test]
    fn cost_apis_are_polled_at_most_hourly() {
        let api = Provider::OpenAiApi;
        let mut schedule = started(300);
        schedule.finished(api, Status::Ok, None, T);
        schedule.set_interval(60, T);
        let waited = (0..=3600).find(|wait| schedule.start(T + wait).contains(&api));
        assert_eq!(waited, Some(3600));
    }

    #[test]
    fn changing_a_source_discards_the_running_poll() {
        let mut schedule = started(300);
        schedule.restart(CLAUDE);
        assert!(!schedule.finished(CLAUDE, Status::Ok, None, T));
        assert_eq!(wait(&mut schedule, T), 0);
        assert!(schedule.finished(CLAUDE, Status::Ok, None, T));
        assert_eq!(wait(&mut schedule, T), 300);
    }

    #[test]
    fn hidden_tools_are_not_polled_until_shown_again() {
        let mut schedule = started(300);
        schedule.finished(CLAUDE, Status::Ok, None, T);
        schedule.set_enabled(|provider| provider != CLAUDE);
        assert_eq!(wait(&mut schedule, T), -1);
        schedule.set_enabled(|_| true);
        assert_eq!(wait(&mut schedule, T + 2 * MAX_BACKOFF_SECS), 0);
    }

    #[test]
    fn reset_is_followed_up_soon_but_not_too_often() {
        for (reset_in, expected) in [(100, 105), (10, 60), (-10, 300), (900, 300)] {
            let mut schedule = started(300);
            schedule.finished(CLAUDE, Status::Ok, Some(T + reset_in), T);
            assert_eq!(wait(&mut schedule, T), expected, "{reset_in}");
        }
    }
}
