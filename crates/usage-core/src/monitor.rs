//! 백그라운드에서 도구를 조회하고 바뀐 것을 알린다.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::Duration;

use crate::alerts::{Alert, Alerts};
use crate::collect::{Config, collect, unix_now};
use crate::history::{History, HistorySeries};
use crate::provider::Provider;
use crate::settings::Settings;
use crate::snapshot::UsageSnapshot;
use crate::tracker::Tracker;

/// statusline으로 받은 값을 2초 안에 화면에 반영하기 위한 간격.
const TICK: Duration = Duration::from_secs(1);

/// 버려지면 조회를 멈춘다. 이미 실행 중인 CLI는 끝나거나 시간이 다 되면 정리된다.
pub struct Monitor {
    shared: Arc<Shared>,
}

struct Shared {
    state: Mutex<State>,
    on_event: Box<dyn Fn(Event) + Send + Sync>,
}

struct State {
    config: Config,
    tracker: Tracker,
    alerts: Alerts,
    alert_percents: Vec<u32>,
}

#[derive(Debug)]
pub enum Event {
    /// 화면에 보일 내용이 달라졌다.
    Changed,
    Alert(Alert),
}

impl Monitor {
    /// `on_event`는 다른 스레드에서 불린다. 그 안에서 `Monitor`의 메서드를 불러도 된다.
    pub fn start(
        mut config: Config,
        settings: &Settings,
        on_event: impl Fn(Event) + Send + Sync + 'static,
    ) -> rusqlite::Result<Self> {
        config.apply(settings);
        let history = History::open_in(&config.data_dir).or_else(|error| {
            eprintln!("이력 파일을 열지 못해 이번 실행 동안만 기록함: {error}");
            History::in_memory()
        })?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                tracker: Tracker::new(config.data_dir.clone(), history, settings),
                alerts: Alerts::load(&config.data_dir),
                alert_percents: settings.alert_percents.clone(),
                config,
            }),
            on_event: Box::new(on_event),
        });
        let weak = Arc::downgrade(&shared);
        thread::spawn(move || run(&weak));
        Ok(Self { shared })
    }

    pub fn snapshots(&self) -> Vec<UsageSnapshot> {
        self.shared.lock().tracker.shown().to_vec()
    }

    /// 지금까지 `span_secs` 동안의 이력.
    pub fn history(&self, provider: &str, span_secs: i64) -> rusqlite::Result<Vec<HistorySeries>> {
        let now = unix_now();
        let state = self.shared.lock();
        state.tracker.history.series(provider, now - span_secs, now)
    }

    /// 예정 시각을 기다리지 않고 조회한다. 이미 조회 중인 도구는 건너뛴다.
    pub fn refresh(&self) {
        self.shared.lock().tracker.schedule.make_due();
        self.shared.tick();
    }

    pub fn apply(&self, settings: &Settings) {
        let mut state = self.shared.lock();
        let changed = state.config.apply(settings);
        state.tracker.apply(settings, unix_now());
        state.alert_percents.clone_from(&settings.alert_percents);
        for provider in changed {
            state.tracker.restart(provider);
        }
        drop(state);
        self.shared.tick();
    }

    /// 등록한 키가 바뀌었다. 다른 조직의 키일 수 있으므로 처음부터 다시 조회한다.
    pub fn key_changed(&self, provider: Provider) {
        self.shared.lock().tracker.restart(provider);
        self.shared.tick();
    }
}

fn run(shared: &Weak<Shared>) {
    while let Some(shared) = shared.upgrade() {
        shared.tick();
        drop(shared);
        thread::sleep(TICK);
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tick(self: &Arc<Self>) {
        let now = unix_now();
        let mut state = self.lock();
        for provider in state.tracker.schedule.start(now) {
            let config = state.config.clone();
            let shared = Arc::clone(self);
            thread::spawn(move || {
                let result = collect(&config, provider);
                let now = unix_now();
                let mut state = shared.lock();
                state.tracker.finished(provider, result, now);
                shared.publish(state, now);
            });
        }
        self.publish(state, now);
    }

    fn publish(&self, mut state: MutexGuard<'_, State>, now: i64) {
        if !state.tracker.advance(now) {
            return;
        }
        let State {
            tracker,
            alerts,
            alert_percents,
            ..
        } = &mut *state;
        let alerts = alerts.check(tracker.shown(), alert_percents);
        // 알림을 받은 쪽이 바로 상태를 읽을 수 있도록 잠금을 먼저 푼다.
        drop(state);
        (self.on_event)(Event::Changed);
        for alert in alerts {
            (self.on_event)(Event::Alert(alert));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::tests::{openai_page, server};
    use crate::locate::Locator;
    use crate::secret::ApiKey;
    use std::time::Instant;

    const API: &str = "openai-api";

    fn wait_until(what: &str, done: impl Fn() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(10), "{what}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn api_history_restarts_when_the_budget_or_key_changes() {
        let dir = tempfile::tempdir().unwrap();
        let page = |spent| ("200 OK", openai_page(spent, "null"));
        let (base, requests) = server(vec![page(40.0), page(40.0), page(40.0), page(5.0)]);
        let mut config = Config::from_env().unwrap();
        config.data_dir = dir.path().to_owned();
        config.locator = Locator::only(dir.path());
        config.api_key = |_| ApiKey::parse("test-key");
        config.api_base = Some(base);

        let mut settings = Settings::default();
        let monitor = Monitor::start(config, &settings, |_| {}).unwrap();
        let api = || monitor.snapshots().into_iter().find(|s| s.provider == API);
        let percents = || {
            let series = monitor.history(API, 3600).unwrap();
            let points = series.into_iter().flat_map(|one| one.points);
            points.map(|point| point.used_percent).collect::<Vec<_>>()
        };
        thread::sleep(Duration::from_millis(200));
        assert!(requests.try_recv().is_err(), "등록하지 않은 API를 조회함");

        for (budget, expected) in [
            (None, None),
            (Some(100.0), Some(40.0)),
            (Some(50.0), Some(80.0)),
        ] {
            settings.api_budgets.insert(API.to_owned(), budget);
            monitor.apply(&settings);
            wait_until("예산 반영", || {
                api().is_some_and(|s| {
                    s.credits.is_some()
                        && s.windows.first().and_then(|w| w.used_percent) == expected
                })
            });
            assert_eq!(percents(), Vec::from_iter(expected));
        }

        monitor.key_changed(Provider::OpenAiApi);
        wait_until("새 키 반영", || percents() == [10.0]);

        settings.api_budgets.clear();
        monitor.apply(&settings);
        assert_eq!((api(), percents()), (None, Vec::new()));
        assert_eq!(requests.try_iter().count(), 4);
        for entry in std::fs::read_dir(dir.path()).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() {
                let bytes = std::fs::read(&path).unwrap();
                let leaked = bytes.windows(8).any(|part| part == b"test-key");
                assert!(!leaked, "{path:?}에 키가 남음");
            }
        }
    }
}
