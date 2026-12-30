//! 조회한 값과 statusline으로 받은 값을 합쳐 화면에 보여줄 상태를 만든다.

use std::path::PathBuf;

use crate::history::History;
use crate::log;
use crate::provider::Provider;
use crate::schedule::Schedule;
use crate::settings::Settings;
use crate::snapshot::{Status, UsageSnapshot};
use crate::statusline::{self, is_newer};

/// 예측은 하루까지 돌아본다.
const FORECAST_SPAN_SECS: i64 = 24 * 60 * 60;

struct Entry {
    provider: Provider,
    polled: Option<UsageSnapshot>,
    pushed: Option<UsageSnapshot>,
}

pub(crate) struct Tracker {
    data_dir: PathBuf,
    entries: Vec<Entry>,
    enabled: Vec<Provider>,
    shown: Vec<UsageSnapshot>,
    pub schedule: Schedule,
    pub history: History,
}

impl Tracker {
    pub fn new(data_dir: PathBuf, history: History, settings: &Settings) -> Self {
        let entries = Provider::ALL
            .map(|provider| Entry {
                provider,
                polled: None,
                pushed: None,
            })
            .into();
        let mut tracker = Self {
            data_dir,
            entries,
            enabled: Vec::new(),
            shown: Vec::new(),
            schedule: Schedule::new(settings.poll_interval_secs),
            history,
        };
        tracker.apply(settings, 0);
        tracker
    }

    pub fn apply(&mut self, settings: &Settings, now: i64) {
        self.schedule.set_interval(settings.poll_interval_secs, now);
        self.entries
            .sort_by_key(|entry| rank(entry.provider, &settings.provider_order));
        self.enabled = Provider::ALL
            .into_iter()
            .filter(|provider| {
                let registered = settings.api_budgets.contains_key(provider.id());
                let hidden = settings
                    .hidden_providers
                    .iter()
                    .any(|id| id == provider.id());
                !hidden && (registered || !provider.is_api())
            })
            .collect();
        let enabled = &self.enabled;
        self.schedule
            .set_enabled(|provider| enabled.contains(&provider));
    }

    /// 조회 방법이 바뀐 도구를 바로 다시 조회한다. 예산과 비교한 비율은 기준이 달라졌으므로 지운다.
    pub fn restart(&mut self, provider: Provider) {
        self.schedule.restart(provider);
        if !provider.is_api() {
            return;
        }
        for entry in self.entries.iter_mut().filter(|e| e.provider == provider) {
            entry.polled = None;
        }
        if let Err(error) = self.history.forget(provider.id()) {
            log::write(format_args!("이력을 지우지 못함: {error}"));
        }
    }

    pub fn shown(&self) -> &[UsageSnapshot] {
        &self.shown
    }

    pub fn finished(&mut self, provider: Provider, result: UsageSnapshot, now: i64) {
        let last = self.entries.iter().find(|e| e.provider == provider);
        if last.is_some_and(|last| is_rising(last.polled.as_ref(), &result)) {
            self.schedule.rose(provider, now);
        }
        let windows = result.windows.iter().filter(|window| !window.disabled);
        let next_reset = windows.filter_map(|window| window.resets_at).min();
        let usable = self
            .schedule
            .finished(provider, result.status, next_reset, now);
        if !usable {
            return;
        }
        self.save(&result);
        for entry in self.entries.iter_mut().filter(|e| e.provider == provider) {
            entry.polled = Some(match entry.polled.take() {
                Some(last) => keep_last_values(last, result.clone()),
                None => result.clone(),
            });
        }
    }

    /// 새로 들어온 값과 흐른 시간을 반영한다. 화면에 보일 내용이 달라졌으면 `true`.
    pub fn advance(&mut self, now: i64) -> bool {
        let mut accepted = Vec::new();
        for entry in &mut self.entries {
            let pushed = statusline::read(&self.data_dir, entry.provider);
            if pushed != entry.pushed {
                accepted.extend(
                    pushed
                        .as_ref()
                        .and_then(|pushed| news(entry.polled.as_ref(), pushed)),
                );
                entry.pushed = pushed;
            }
        }
        accepted.iter().for_each(|snapshot| self.save(snapshot));

        let interval = self.schedule.interval();
        let shown: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| self.enabled.contains(&entry.provider))
            .filter_map(|entry| {
                combine(entry.polled.as_ref(), entry.pushed.as_ref(), now, interval)
            })
            .collect();
        let changed = shown != self.shown;
        self.shown = shown;
        changed
    }

    /// 이 속도면 초기화되기 전에 한도를 다 쓰는 시각. 그래프에 보이는 예상과 같은 계산이다.
    pub fn exhausts_at(&self, provider: &str, window_id: &str, now: i64) -> Option<i64> {
        let series = self
            .history
            .series(provider, now - FORECAST_SPAN_SECS, now)
            .ok()?;
        let one = series.into_iter().find(|one| one.window_id == window_id)?;
        one.forecast?.exhausts_at
    }

    fn save(&mut self, snapshot: &UsageSnapshot) {
        // 이력을 남기지 못해도 현재 값은 보여줄 수 있다.
        if let Err(error) = self.history.record(snapshot) {
            log::change("이력을 저장하지 못함", error);
        }
    }
}

/// 화면에 놓을 자리. 사용자가 순서를 정하지 않은 도구는 정한 도구 뒤에 기본 순서로 놓는다.
fn rank(provider: Provider, order: &[String]) -> (usize, Option<usize>) {
    let chosen = order.iter().position(|id| id == provider.id());
    let default = Provider::ALL.iter().position(|other| *other == provider);
    (chosen.unwrap_or(order.len()), default)
}

/// 지난번 조회보다 사용률이 오른 한도가 있는지.
fn is_rising(last: Option<&UsageSnapshot>, new: &UsageSnapshot) -> bool {
    let last = last.map(|last| last.windows.as_slice()).unwrap_or_default();
    new.windows.iter().any(|new| {
        last.iter().any(|old| {
            old.id == new.id && old.used_percent.is_some() && new.used_percent > old.used_percent
        })
    })
}

/// 조회에 실패하면 마지막으로 읽은 값을 유지하고 실패했다는 사실만 표시한다.
fn keep_last_values(last: UsageSnapshot, result: UsageSnapshot) -> UsageSnapshot {
    if result.status == Status::Error && last.observed_at.is_some() {
        UsageSnapshot {
            status: result.status,
            reason: result.reason,
            ..last
        }
    } else {
        result
    }
}

/// statusline으로 받은 값 가운데 조회한 값보다 나중 상태인 것만 남긴다.
fn news(polled: Option<&UsageSnapshot>, pushed: &UsageSnapshot) -> Option<UsageSnapshot> {
    let mut news = pushed.clone();
    if let Some(polled) = polled {
        if polled.observed_at >= pushed.observed_at {
            return None;
        }
        // 가만히 있던 세션은 옛 값을 방금 받은 것처럼 보낸다.
        news.windows.retain(|new| {
            !polled
                .windows
                .iter()
                .any(|old| old.id == new.id && is_newer(old, new))
        });
    }
    (!news.windows.is_empty()).then_some(news)
}

fn combine(
    polled: Option<&UsageSnapshot>,
    pushed: Option<&UsageSnapshot>,
    now: i64,
    interval: i64,
) -> Option<UsageSnapshot> {
    let Some(polled) = polled else {
        return pushed.map(|pushed| pushed.clone().at(now, interval));
    };
    if polled.observed_at.is_some() {
        return Some(overlay(polled.clone(), pushed).at(now, interval));
    }
    let pushed = pushed.map(|pushed| pushed.clone().at(now, interval));
    Some(match pushed {
        Some(pushed) if polled.status == Status::Error => pushed,
        // 로그아웃처럼 사용자가 조치할 일이 있으면 오래된 값으로 가리지 않는다.
        Some(pushed) if pushed.status == Status::Ok => pushed,
        _ => polled.clone(),
    })
}

/// 조회한 값 위에 더 새로운 값을 덧씌운다. statusline에는 일부 한도만 있으므로 나머지는 조회한 값을 쓴다.
fn overlay(mut base: UsageSnapshot, pushed: Option<&UsageSnapshot>) -> UsageSnapshot {
    let Some(news) = pushed.and_then(|pushed| news(Some(&base), pushed)) else {
        return base;
    };
    let mut all_updated = true;
    for window in &mut base.windows {
        match news.windows.iter().find(|new| new.id == window.id) {
            Some(new) => window.clone_from(new),
            None => all_updated &= window.disabled,
        }
    }
    // 일부만 새 값이면 측정 시각은 가장 오래된 값에 맞춘다. 실제보다 새것처럼 보이면 안 된다.
    if all_updated {
        base.observed_at = news.observed_at;
        base.status = Status::Ok;
        base.reason = None;
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::DEFAULT_INTERVAL_SECS;
    use crate::snapshot::{Reason, Source, UsageWindow};

    const T: i64 = 1_738_420_000;
    const CLAUDE: Provider = Provider::ClaudeCode;

    fn window(id: &str, used: f64) -> UsageWindow {
        UsageWindow {
            id: id.into(),
            group: None,
            window_minutes: Some(300),
            used_percent: Some(used),
            resets_at: Some(T + 7200),
            disabled: false,
        }
    }

    fn polled(at: i64, windows: &[(&str, f64)]) -> UsageSnapshot {
        let windows = windows.iter().map(|(id, used)| window(id, *used)).collect();
        UsageSnapshot::measured(CLAUDE, Source::Cli, at, windows).with_plan(Some("pro".into()))
    }

    fn pushed(at: i64, windows: &[(&str, f64)]) -> UsageSnapshot {
        UsageSnapshot {
            source: Source::Statusline,
            plan: None,
            ..polled(at, windows)
        }
    }

    fn failed(reason: Reason) -> UsageSnapshot {
        UsageSnapshot::failed(CLAUDE, Source::Cli, reason)
    }

    fn used(snapshot: &UsageSnapshot) -> Vec<Option<f64>> {
        snapshot.windows.iter().map(|w| w.used_percent).collect()
    }

    fn tracker(dir: &tempfile::TempDir) -> Tracker {
        Tracker::new(
            dir.path().into(),
            History::in_memory().unwrap(),
            &Settings::default(),
        )
    }

    #[test]
    fn a_fast_pace_tells_when_the_limit_runs_out() {
        let dir = tempfile::tempdir().unwrap();
        let mut tracker = tracker(&dir);
        for (minutes, used) in [(0, 40.0), (15, 50.0), (30, 60.0)] {
            let at = T + minutes * 60;
            tracker.finished(
                CLAUDE,
                polled(at, &[("five_hour", used), ("other", 5.0)]),
                at,
            );
        }
        let now = T + 30 * 60;
        // 30분에 20%씩 썼으므로 남은 40%는 한 시간이면 다 쓴다.
        let at = tracker.exhausts_at("claude-code", "five_hour", now);
        assert_eq!(at, Some(now + 3600));
        assert_eq!(tracker.exhausts_at("claude-code", "other", now), None);
        assert_eq!(tracker.exhausts_at("codex", "five_hour", now), None);
    }

    #[test]
    fn usage_that_went_up_since_the_last_poll_is_followed_closely() {
        let last = polled(T, &[("five_hour", 20.0), ("seven_day", 50.0)]);
        let new = |five, week| polled(T + 300, &[("five_hour", five), ("seven_day", week)]);
        assert!(is_rising(Some(&last), &new(21.0, 50.0)));
        assert!(!is_rising(Some(&last), &new(20.0, 50.0)));
        assert!(!is_rising(Some(&last), &new(0.0, 50.0))); // 리셋
        assert!(!is_rising(None, &new(20.0, 50.0))); // 처음 읽은 값
        let mut unknown = last.clone();
        unknown.windows[0].used_percent = None;
        assert!(!is_rising(Some(&unknown), &new(20.0, 50.0)));

        let dir = tempfile::tempdir().unwrap();
        let mut tracker = tracker(&dir);
        let mut polls = Vec::new();
        for now in T..=T + 1500 {
            if tracker.schedule.start(now).contains(&CLAUDE) {
                polls.push(now - T);
                let used = if now < T + 300 { 20.0 } else { 21.0 };
                tracker.finished(CLAUDE, polled(now, &[("five_hour", used)]), now);
            }
        }
        assert_eq!(polls, [0, 300, 360, 420, 480, 540, 600, 900, 1200, 1500]);
    }

    #[test]
    fn tools_are_shown_in_the_chosen_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut tracker = tracker(&dir);
        for provider in Provider::ALL {
            let failed = UsageSnapshot::failed(provider, Source::Cli, Reason::NotInstalled);
            tracker.finished(provider, failed, T);
        }
        let mut shown = |order: &[&str]| {
            let settings = Settings {
                provider_order: order.iter().map(ToString::to_string).collect(),
                ..Settings::default()
            };
            tracker.apply(&settings, T);
            tracker.advance(T);
            let ids = tracker.shown().iter().map(|s| s.provider.clone());
            ids.collect::<Vec<_>>().join(" ")
        };
        assert_eq!(shown(&[]), "claude-code codex");
        assert_eq!(shown(&["codex"]), "codex claude-code");
        // 앞 버전에서 고른 도구를 이 버전이 모를 수 있다.
        assert_eq!(shown(&["gone", "codex"]), "codex claude-code");
        assert_eq!(shown(&[]), "claude-code codex");
    }

    #[test]
    fn newer_push_updates_values_but_not_the_age_of_untouched_limits() {
        let base = polled(T, &[("five_hour", 20.0), ("weekly_scoped:x", 50.0)]);
        let shown = combine(
            Some(&base),
            Some(&pushed(T + 60, &[("five_hour", 25.0)])),
            T + 60,
            DEFAULT_INTERVAL_SECS,
        )
        .unwrap();
        assert_eq!(used(&shown), [Some(25.0), Some(50.0)]);
        assert_eq!(shown.observed_at, Some(T));

        let base = polled(T, &[("five_hour", 20.0)]);
        let shown = combine(
            Some(&base),
            Some(&pushed(T + 60, &[("five_hour", 25.0)])),
            T + 60,
            DEFAULT_INTERVAL_SECS,
        )
        .unwrap();
        assert_eq!(shown.observed_at, Some(T + 60));
        assert_eq!(shown.plan.as_deref(), Some("pro"));
    }

    #[test]
    fn old_values_from_an_idle_session_are_ignored() {
        let base = polled(T, &[("five_hour", 40.0)]);
        for stale in [
            pushed(T - 1, &[("five_hour", 90.0)]),
            pushed(T + 60, &[("five_hour", 30.0)]),
        ] {
            assert_eq!(
                combine(Some(&base), Some(&stale), T + 60, DEFAULT_INTERVAL_SECS),
                Some(base.clone())
            );
        }
    }

    #[test]
    fn push_covers_a_failed_poll_but_old_push_does_not_hide_a_sign_out() {
        let push = pushed(T, &[("five_hour", 40.0)]);
        let status = |polled: &UsageSnapshot, now| {
            let shown = combine(Some(polled), Some(&push), now, DEFAULT_INTERVAL_SECS);
            shown.unwrap().reason
        };
        assert_eq!(
            status(&failed(Reason::PollFailed), T + 3600),
            Some(Reason::SourceIdle)
        );
        assert_eq!(
            status(&failed(Reason::NotSignedIn), T + 3600),
            Some(Reason::NotSignedIn)
        );
        assert_eq!(status(&failed(Reason::NotInstalled), T + 10), None);
    }

    #[test]
    fn failed_poll_keeps_the_last_values_until_they_reset() {
        let dir = tempfile::tempdir().unwrap();
        let mut tracker = tracker(&dir);
        tracker.finished(CLAUDE, polled(T, &[("five_hour", 40.0)]), T);
        assert!(tracker.advance(T));
        assert!(!tracker.advance(T + 1));

        for _ in 0..2 {
            tracker.finished(CLAUDE, failed(Reason::PollFailed), T + 300);
        }
        assert!(tracker.advance(T + 300));
        let shown = &tracker.shown()[0];
        assert_eq!(
            (shown.reason, shown.observed_at),
            (Some(Reason::PollFailed), Some(T))
        );
        assert_eq!(used(shown), [Some(40.0)]);

        assert!(tracker.advance(T + 7200));
        assert_eq!(used(&tracker.shown()[0]), [None]);

        tracker.finished(CLAUDE, failed(Reason::NotSignedIn), T + 7300);
        tracker.advance(T + 7300);
        assert!(tracker.shown()[0].windows.is_empty());
    }

    #[test]
    fn polled_values_turn_old_only_when_the_next_poll_is_overdue() {
        let idle = Some(Reason::SourceIdle);
        for (interval, age, expected) in [
            (300, 900, None),
            (300, 901, idle),
            (600, 900, None),
            (600, 901, idle),
            (1800, 16 * 60, None),
            (1800, 35 * 60, None),
            (1800, 35 * 60 + 1, idle),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let mut tracker = tracker(&dir);
            let settings = Settings {
                poll_interval_secs: interval,
                ..Settings::default()
            };
            tracker.apply(&settings, T);
            tracker.finished(CLAUDE, polled(T, &[("five_hour", 40.0)]), T);
            tracker.advance(T + age);
            assert_eq!(tracker.shown()[0].reason, expected, "{interval} {age}");
        }
    }

    #[test]
    fn the_poll_interval_does_not_change_when_other_sources_turn_old() {
        let push = pushed(T, &[("five_hour", 40.0)]);
        let spend = UsageSnapshot {
            source: Source::AdminApi,
            ..polled(T, &[])
        };
        for (polled, pushed, limit) in [
            (None, Some(&push), 15 * 60),
            (Some(&spend), None, 26 * 3600),
        ] {
            let reason = |age| combine(polled, pushed, T + age, 1800).unwrap().reason;
            assert_eq!(reason(limit), None);
            assert_eq!(reason(limit + 1), Some(Reason::SourceIdle));
        }
    }

    #[test]
    fn both_sources_are_recorded_in_history_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut tracker = tracker(&dir);
        tracker.finished(CLAUDE, polled(T, &[("five_hour", 10.0)]), T);
        statusline::record(dir.path(), CLAUDE, pushed(T + 5, &[("five_hour", 12.0)])).unwrap();
        for second in 5..10 {
            tracker.advance(T + second);
        }
        let series = tracker.history.series(CLAUDE.id(), T, T + 10).unwrap();
        let points: Vec<_> = series[0].points.iter().map(|p| p.used_percent).collect();
        assert_eq!(points, [10.0, 12.0]);
    }

    #[test]
    fn hidden_tools_disappear_and_come_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut tracker = tracker(&dir);
        tracker.finished(CLAUDE, polled(T, &[("five_hour", 10.0)]), T);
        tracker.advance(T);
        let hide = Settings {
            hidden_providers: vec!["claude-code".into()],
            ..Settings::default()
        };
        tracker.apply(&hide, T);
        assert!(tracker.advance(T));
        assert!(tracker.shown().is_empty());
        tracker.apply(&Settings::default(), T);
        assert!(tracker.advance(T));
        assert_eq!(tracker.shown().len(), 1);
    }
}
