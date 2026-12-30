//! 백그라운드에서 도구를 조회하고 바뀐 것을 알린다.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::Duration;

use crate::alerts::{Alert, AlertKind, Alerts, Rules};
use crate::collect::{Config, collect, unix_now};
use crate::connect::{self, ConnectError, ConnectStep};
use crate::history::{History, HistorySeries};
use crate::phone;
use crate::process::WAIT_POLL;
use crate::provider::Provider;
use crate::settings::Settings;
use crate::snapshot::UsageSnapshot;
use crate::tracker::Tracker;

/// statusline으로 받은 값을 2초 안에 화면에 반영하기 위한 간격.
const TICK: Duration = Duration::from_secs(1);
/// 연결한 뒤 첫 조회가 끝났는지 확인하는 간격.
const CONNECT_POLL: Duration = Duration::from_millis(100);

const PHONE_TIMEOUT: Duration = Duration::from_secs(15);
/// 휴대폰 알림을 맡기지 못했을 때 다시 해 보기까지의 간격.
const PHONE_RETRY_SECS: i64 = 5 * 60;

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
    rules: Rules,
    phone: Phone,
    connecting: BTreeMap<&'static str, Connecting>,
}

struct Phone {
    /// 켜 두었을 때만 있다.
    topic: Option<String>,
    sending: bool,
    retry_at: i64,
}

impl Phone {
    fn topic(settings: &Settings) -> Option<String> {
        settings
            .phone_topic
            .clone()
            .filter(|_| settings.phone_alerts)
    }
}

struct Connecting {
    step: ConnectStep,
    cancelled: Arc<AtomicBool>,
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
                rules: Rules::new(settings),
                phone: Phone {
                    topic: Phone::topic(settings),
                    sending: false,
                    retry_at: 0,
                },
                connecting: BTreeMap::new(),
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
        state.rules = Rules::new(settings);
        state.phone.topic = Phone::topic(settings);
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

    /// 휴대폰에 시험 알림을 보낸다. 켜 두지 않았으면 아무것도 하지 않는다.
    pub fn test_phone(&self) -> Result<(), String> {
        let state = self.shared.lock();
        let (topic, base) = (state.phone.topic.clone(), state.config.phone_base.clone());
        drop(state);
        topic.map_or(Ok(()), |topic| {
            phone::send(
                base.as_deref(),
                &topic,
                phone::TEST_TEXT,
                None,
                PHONE_TIMEOUT,
            )
        })
    }

    /// 도구를 설치하고 로그인하게 한다. 끝나거나 취소할 때까지 몇 분이고 돌아오지 않는다.
    /// 단계가 바뀔 때마다 `Event::Changed`로 알린다.
    pub fn connect(&self, provider: Provider) -> Result<(), ConnectError> {
        let id = provider.id();
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut state = self.shared.lock();
        if state.connecting.contains_key(id) {
            return Err(ConnectError::Busy);
        }
        let connecting = Connecting {
            step: ConnectStep::Checking,
            cancelled: Arc::clone(&cancelled),
        };
        state.connecting.insert(id, connecting);
        let config = state.config.clone();
        drop(state);

        let set_step = |step| {
            if let Some(connecting) = self.shared.lock().connecting.get_mut(id) {
                connecting.step = step;
            }
            (self.shared.on_event)(Event::Changed);
        };
        let result = connect::connect(&config, provider, &cancelled, set_step);

        // 새 값이 나오기 전에 끝났다고 하면 화면이 잠깐 로그인하기 전으로 돌아간다.
        set_step(ConnectStep::Checking);
        self.shared.lock().tracker.restart(provider);
        self.shared.tick();
        while self.shared.lock().tracker.schedule.is_pending(provider) {
            thread::sleep(CONNECT_POLL);
        }
        self.shared.lock().connecting.remove(id);
        (self.shared.on_event)(Event::Changed);
        result
    }

    /// 앱을 끝내기 전에 부른다. 로그인을 기다리던 명령이 혼자 남지 않게 한다.
    pub fn stop_connecting(&self) {
        let state = self.shared.lock();
        for connecting in state.connecting.values() {
            connecting.cancelled.store(true, Ordering::Relaxed);
        }
        let waiting = !state.connecting.is_empty();
        drop(state);
        if waiting {
            thread::sleep(3 * WAIT_POLL);
        }
    }

    pub fn cancel_connect(&self, provider: Provider) {
        if let Some(connecting) = self.shared.lock().connecting.get(provider.id()) {
            connecting.cancelled.store(true, Ordering::Relaxed);
        }
    }

    /// 연결하는 중인 도구와 지금 단계.
    pub fn connecting(&self) -> BTreeMap<&'static str, ConnectStep> {
        let state = self.shared.lock();
        let steps = state.connecting.iter().map(|(id, one)| (*id, one.step));
        steps.collect()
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

    fn publish(self: &Arc<Self>, mut state: MutexGuard<'_, State>, now: i64) {
        let changed = state.tracker.advance(now);
        let State {
            tracker,
            alerts: record,
            rules,
            ..
        } = &mut *state;
        let alerts = if changed {
            record.check(tracker.shown(), rules, now)
        } else {
            Vec::new()
        };
        // 값이 그대로여도 방금 켰거나 지난번에 보내지 못했으면 보낼 것이 있다.
        self.tell_phone(&mut state, &alerts, now);
        // 알림을 받은 쪽이 바로 상태를 읽을 수 있도록 잠금을 먼저 푼다.
        drop(state);
        if changed {
            (self.on_event)(Event::Changed);
        }
        for alert in alerts {
            (self.on_event)(Event::Alert(alert));
        }
    }

    /// 앞으로 초기화될 한도는 그 시각에 맞춰 맡겨 두고, 맡기지 못한 채 초기화된 것은 바로 보낸다.
    fn tell_phone(self: &Arc<Self>, state: &mut State, alerts: &[Alert], now: i64) {
        let Some(topic) = state.phone.topic.clone() else {
            return;
        };
        let missed = alerts.iter().any(|alert| match alert.kind {
            AlertKind::Reset { at, .. } => at.is_none_or(|at| !state.alerts.is_scheduled(at)),
            _ => false,
        });
        let waiting = state.phone.sending || now < state.phone.retry_at;
        let upcoming = if waiting {
            Vec::new()
        } else {
            state
                .alerts
                .to_schedule(state.tracker.shown(), &state.rules, now)
        };
        if !missed && upcoming.is_empty() {
            return;
        }

        state.phone.sending |= !upcoming.is_empty();
        let base = state.config.phone_base.clone();
        let shared = Arc::clone(self);
        thread::spawn(move || {
            let send = |at| {
                let result = phone::send(
                    base.as_deref(),
                    &topic,
                    phone::RESET_TEXT,
                    at,
                    PHONE_TIMEOUT,
                );
                result
                    .inspect_err(|error| eprintln!("휴대폰으로 알리지 못함: {error}"))
                    .is_ok()
            };
            if missed {
                send(None);
            }
            if upcoming.is_empty() {
                return;
            }
            let mut retry_at = 0;
            for (key, at) in upcoming {
                if send(Some(at)) {
                    shared.lock().alerts.scheduled(key, at);
                } else {
                    retry_at = now + PHONE_RETRY_SECS;
                }
            }
            let mut state = shared.lock();
            state.phone.sending = false;
            state.phone.retry_at = retry_at;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::tests::{openai_page, server};
    use crate::locate::Locator;
    use crate::secret::ApiKey;
    #[cfg(unix)]
    use crate::snapshot::Reason;
    use std::time::Instant;

    const API: &str = "openai-api";

    fn wait_until(what: &str, done: impl Fn() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(10), "{what}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[cfg(unix)]
    #[test]
    fn connecting_ends_only_after_the_new_value_is_shown() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("claude");
        let script = r#"#!/bin/sh
            cd "$(dirname "$0")"
            case "$1 $2" in
            "auth login") sleep 0.5; touch signed-in;;
            "auth status") [ -e signed-in ] && echo '{"loggedIn":true,"authMethod":"claude.ai"}' || { echo '{"loggedIn":false}'; exit 1; };;
            *) sleep 0.3; echo '{"type":"assistant","usage_report":{"rate_limits":{"limits":[{"kind":"session","group":"session","percent":21,"resets_at":null,"scope":null}]}}}';;
            esac
        "#;
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut config = Config::from_env().unwrap();
        config.data_dir = dir.path().join("data");
        config.locator = Locator::only(dir.path());

        let monitor = Monitor::start(config, &Settings::default(), |_| {}).unwrap();
        let reason = || {
            let shown = monitor.snapshots();
            let claude = shown.iter().find(|s| s.provider == "claude-code");
            claude.map(|s| s.reason)
        };
        wait_until("로그아웃 상태 표시", || {
            reason() == Some(Some(Reason::NotSignedIn))
        });
        thread::scope(|scope| {
            let connecting = scope.spawn(|| monitor.connect(Provider::ClaudeCode));
            wait_until("로그인 단계", || {
                monitor.connecting().get("claude-code") == Some(&ConnectStep::SigningIn)
            });
            let again = monitor.connect(Provider::ClaudeCode);
            assert_eq!(again, Err(ConnectError::Busy));
            wait_until("연결 끝", || monitor.connecting().is_empty());
            assert_eq!(reason(), Some(None));
            assert_eq!(connecting.join().unwrap(), Ok(()));
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_reset_is_left_with_the_phone_server_once() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("claude");
        let reset = unix_now() + 7200;
        let at = jiff::Timestamp::from_second(reset).unwrap();
        let script = format!(
            r#"#!/bin/sh
            case "$1" in
            auth) echo '{{"loggedIn":true,"authMethod":"claude.ai"}}';;
            *) echo '{{"type":"assistant","usage_report":{{"rate_limits":{{"limits":[{{"kind":"session","group":"session","percent":84,"resets_at":"{at}","scope":null}}]}}}}}}';;
            esac
        "#
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let ok = || ("200 OK", "{}".to_owned());
        let (base, requests) = server(vec![ok(), ok(), ok()]);
        let mut config = Config::from_env().unwrap();
        config.data_dir = dir.path().join("data");
        config.locator = Locator::only(dir.path());
        config.phone_base = Some(base);

        let mut settings = Settings::default();
        let monitor = Monitor::start(config, &settings, |_| {}).unwrap();
        wait_until("첫 조회", || {
            monitor.snapshots().iter().any(|s| {
                s.windows
                    .first()
                    .is_some_and(|w| w.used_percent == Some(84.0))
            })
        });
        monitor.test_phone().unwrap();
        assert!(requests.try_recv().is_err(), "켜지 않았는데 보냄");

        settings.phone_alerts = true;
        settings.phone_topic = Some("ai-test".into());
        monitor.apply(&settings);
        let wait = Duration::from_secs(10);
        let request = requests.recv_timeout(wait).unwrap().to_lowercase();
        assert!(request.starts_with("post /ai-test "), "{request}");
        assert!(request.contains(&format!("\nat: {reset}")), "{request}");
        assert!(
            !request.contains("claude") && !request.contains("84"),
            "{request}"
        );
        wait_until("맡긴 기록", || {
            monitor.shared.lock().alerts.is_scheduled(reset)
        });
        thread::sleep(Duration::from_millis(1100));
        monitor.refresh();
        thread::sleep(Duration::from_millis(500));
        assert!(requests.try_recv().is_err(), "같은 초기화를 두 번 맡김");

        monitor.test_phone().unwrap();
        assert!(requests.recv_timeout(wait).unwrap().contains("시험 알림"));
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
