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
use crate::log;
use crate::phone::{self, Target, ntfy, telegram};
use crate::process::WAIT_POLL;
use crate::provider::Provider;
use crate::recent::{PhoneStatus, Recent, SentAlert};
use crate::settings::Settings;
use crate::snapshot::UsageSnapshot;
use crate::tracker::Tracker;

/// statusline으로 받은 값을 2초 안에 화면에 반영하기 위한 간격.
const TICK: Duration = Duration::from_secs(1);
/// 연결한 뒤 첫 조회가 끝났는지 확인하는 간격.
const CONNECT_POLL: Duration = Duration::from_millis(100);

/// 휴대폰으로 보내지 못했을 때 다시 해 보기까지의 간격.
const PHONE_RETRY_SECS: i64 = 5 * 60;
/// 초기화된 지 이만큼 지난 소식은 보내지 않는다.
const PHONE_GIVE_UP_SECS: i64 = 60 * 60;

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
    recent: Recent,
    phone: Phone,
    connecting: BTreeMap<&'static str, Connecting>,
}

#[derive(Default)]
struct Phone {
    /// 켜고 연결했을 때만 있다.
    target: Option<Target>,
    sending: bool,
    retry_at: i64,
    /// 아직 보내지 못한 소식 가운데 마지막으로 초기화된 시각.
    unsent_since: Option<i64>,
}

impl Phone {
    fn new(settings: &Settings) -> Self {
        Self {
            target: Target::new(settings),
            ..Self::default()
        }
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
        log::change("설정", settings.summary());
        let history = History::open_in(&config.data_dir).or_else(|error| {
            log::write(format_args!(
                "이력 파일을 열지 못해 이번 실행 동안만 기록함: {error}"
            ));
            History::in_memory()
        })?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                tracker: Tracker::new(config.data_dir.clone(), history, settings),
                alerts: Alerts::load(&config.data_dir),
                rules: Rules::new(settings),
                recent: Recent::load(&config.data_dir),
                phone: Phone::new(settings),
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

    /// 최근에 보낸 알림. 새것이 앞에 온다.
    pub fn recent_alerts(&self) -> Vec<SentAlert> {
        self.shared.lock().recent.list()
    }

    /// 예정 시각을 기다리지 않고 조회한다. 이미 조회 중인 도구는 건너뛴다.
    pub fn refresh(&self) {
        self.shared.lock().tracker.schedule.make_due();
        self.shared.tick();
    }

    pub fn apply(&self, settings: &Settings) {
        log::change("설정", settings.summary());
        let mut state = self.shared.lock();
        let changed = state.config.apply(settings);
        state.tracker.apply(settings, unix_now());
        state.rules = Rules::new(settings);
        let phone = Phone::new(settings);
        if state.phone.target != phone.target {
            state.phone = phone;
            state.recent.finish_sending(PhoneStatus::Failed);
        }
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
        let (target, config) = (state.phone.target.clone(), state.config.clone());
        drop(state);
        target.map_or(Ok(()), |target| target.send(&config, phone::TEST_TEXT))
    }

    /// 텔레그램 봇의 토큰을 확인한다. 봇에게 말을 건 사람이 있으면 저장할 값도 돌려준다.
    pub fn find_telegram(&self, token: &str) -> Result<telegram::Bot, String> {
        let base = self.shared.lock().config.phone_base.clone();
        telegram::connect(base.as_deref(), token, phone::TIMEOUT)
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
            log::change(&format!("{id} 연결"), format_args!("{step:?}"));
            if let Some(connecting) = self.shared.lock().connecting.get_mut(id) {
                connecting.step = step;
            }
            (self.shared.on_event)(Event::Changed);
        };
        let result = connect::connect(&config, provider, &cancelled, set_step);
        log::write(format_args!("{id} 연결 끝: {result:?}"));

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

impl State {
    /// 알림을 기록하고, 휴대폰으로 바로 보내야 하는 초기화 소식을 표시해 둔다. 끝내 보내지 못한 소식은 버린다.
    fn record(&mut self, alerts: &[Alert], now: i64) {
        let phone = &mut self.phone;
        let too_old = |since| now - since > PHONE_GIVE_UP_SECS;
        if !phone.sending && phone.unsent_since.is_some_and(too_old) {
            phone.unsent_since = None;
            self.recent.finish_sending(PhoneStatus::Failed);
        }
        for alert in alerts {
            let phone = match alert.kind {
                AlertKind::Reset { at, .. } => self.queue_for_phone(at, now),
                // 휴대폰으로는 초기화됐다는 소식만 보낸다. 다른 알림은 도구 이름 없이 뜻이 통하지 않는다.
                AlertKind::Over(_)
                | AlertKind::ResetsSoon
                | AlertKind::RunsOut { .. }
                | AlertKind::Stopped(_) => None,
            };
            let window = alert.window.as_ref();
            let used = window.and_then(|window| window.used_percent);
            log::write(format_args!(
                "알림 {}/{} {:?}, 사용 {}, 리셋 {}, 휴대폰 {}",
                alert.provider,
                window.map_or("-", |window| &window.id),
                alert.kind,
                used.map_or_else(|| "모름".to_owned(), |used| format!("{used}%")),
                log::time(window.and_then(|window| window.resets_at)),
                phone.map_or_else(|| "해당 없음".to_owned(), |phone| format!("{phone:?}")),
            ));
            self.recent.push(SentAlert {
                at: now,
                alert: alert.clone(),
                phone,
            });
        }
        if !alerts.is_empty() {
            self.recent.save();
        }
    }

    fn queue_for_phone(&mut self, reset_at: Option<i64>, now: i64) -> Option<PhoneStatus> {
        let target = self.phone.target.as_ref()?;
        if let Some(at) = reset_at {
            // 문구에 도구 이름이 없으므로 함께 초기화된 한도는 한 번만 알리면 된다.
            if let Some(told) = self.recent.told(at) {
                return Some(told);
            }
            if target.can_schedule() && self.alerts.is_scheduled(at) {
                return Some(PhoneStatus::Scheduled);
            }
            // 꺼져 있던 동안의 소식을 이제 보내면 문구에 시각이 없어 방금 초기화된 것처럼 보인다.
            if now - at > PHONE_GIVE_UP_SECS {
                return Some(PhoneStatus::TooOld);
            }
        }
        let since = reset_at.map_or(now, |at| at.min(now));
        self.phone.unsent_since = self.phone.unsent_since.max(Some(since));
        Some(PhoneStatus::Sending)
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
        let mut alerts = if changed {
            let exhausts_at = |provider: &str, id: &str| tracker.exhausts_at(provider, id, now);
            record.check(tracker.shown(), exhausts_at, rules, now)
        } else {
            Vec::new()
        };
        let interval = tracker.schedule.interval();
        alerts.extend(record.check_stopped(tracker.shown(), rules, interval, now));
        state.record(&alerts, now);
        // 값이 그대로여도 방금 켰거나 지난번에 보내지 못했으면 보낼 것이 있다.
        self.tell_phone(&mut state, now);
        // 알림을 받은 쪽이 바로 상태를 읽을 수 있도록 잠금을 먼저 푼다.
        drop(state);
        // 조회 중단은 화면의 값이 그대로일 때 알리지만, 최근 알림 목록은 달라진다.
        if changed || !alerts.is_empty() {
            (self.on_event)(Event::Changed);
        }
        for alert in alerts {
            (self.on_event)(Event::Alert(alert));
        }
    }

    /// 맡길 수 있으면 앞으로 초기화될 시각에 맞춰 맡겨 두고, 맡기지 않은 채 초기화된 것은 바로 보낸다.
    fn tell_phone(self: &Arc<Self>, state: &mut State, now: i64) {
        let State {
            phone,
            alerts: record,
            ..
        } = state;
        let Some(target) = phone.target.clone() else {
            return;
        };
        if phone.sending || now < phone.retry_at {
            return;
        }
        let upcoming = if target.can_schedule() {
            record.to_schedule(state.tracker.shown(), &state.rules, now)
        } else {
            Vec::new()
        };
        let unsent = phone.unsent_since.is_some();
        if !unsent && upcoming.is_empty() {
            return;
        }

        phone.sending = true;
        let config = state.config.clone();
        let shared = Arc::clone(self);
        thread::spawn(move || {
            let log = |error: &String| {
                log::write(format_args!("휴대폰으로 알리지 못함: {error}"));
            };
            let mut failed = false;
            if unsent {
                let result = target.send(&config, phone::RESET_TEXT).inspect_err(log);
                if result.is_ok() {
                    log::write("휴대폰으로 알림");
                    let mut state = shared.lock();
                    state.phone.unsent_since = None;
                    state.recent.finish_sending(PhoneStatus::Sent);
                }
                failed |= result.is_err();
            }
            if let Target::Ntfy { topic } = &target {
                let base = config.phone_base.as_deref();
                for (key, at) in upcoming {
                    let text = phone::RESET_TEXT;
                    let result = ntfy::send(base, topic, text, Some(at), phone::TIMEOUT);
                    if result.inspect_err(log).is_ok() {
                        log::write(format_args!(
                            "휴대폰 알림을 {}에 예약함",
                            log::time(Some(at))
                        ));
                        shared.lock().alerts.scheduled(key, at);
                    } else {
                        failed = true;
                    }
                }
            }
            let mut state = shared.lock();
            state.phone.sending = false;
            state.phone.retry_at = if failed { now + PHONE_RETRY_SECS } else { 0 };
            drop(state);
            if unsent {
                (shared.on_event)(Event::Changed);
            }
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
    use crate::settings::PhoneApp;
    #[cfg(unix)]
    use crate::snapshot::Reason;
    use crate::snapshot::UsageWindow;
    use std::time::Instant;

    const API: &str = "openai-api";

    fn reset_alert(at: i64) -> Alert {
        Alert {
            provider: "codex".into(),
            window: Some(UsageWindow {
                id: "codex:300".into(),
                group: None,
                window_minutes: Some(300),
                used_percent: Some(0.0),
                resets_at: None,
                disabled: false,
            }),
            kind: AlertKind::Reset {
                before: 90,
                at: Some(at),
            },
        }
    }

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
    fn running_out_and_a_lost_login_are_told_once() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("claude");
        let now = unix_now();
        let reset = now + 4 * 3600;
        let at = jiff::Timestamp::from_second(reset).unwrap();
        let script = format!(
            r#"#!/bin/sh
            cd "$(dirname "$0")"
            case "$1" in
            auth) [ -e signed-out ] && {{ echo '{{"loggedIn":false}}'; exit 1; }} || echo '{{"loggedIn":true,"authMethod":"claude.ai"}}';;
            *) echo '{{"type":"assistant","usage_report":{{"rate_limits":{{"limits":[{{"kind":"session","group":"session","percent":85,"resets_at":"{at}","scope":null}}]}}}}}}';;
            esac
        "#
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut config = Config::from_env().unwrap();
        config.data_dir = dir.path().join("data");
        config.locator = Locator::only(dir.path());
        let mut history = History::open_in(&config.data_dir).unwrap();
        for (minutes, used) in [(40, 60.0), (20, 72.0)] {
            let window = UsageWindow {
                id: "five_hour".into(),
                group: None,
                window_minutes: Some(300),
                used_percent: Some(used),
                resets_at: Some(reset),
                disabled: false,
            };
            let (provider, source) = (Provider::ClaudeCode, crate::snapshot::Source::Cli);
            let at = now - minutes * 60;
            let past = UsageSnapshot::measured(provider, source, at, vec![window]);
            history.record(&past).unwrap();
        }
        drop(history);

        let (sender, events) = std::sync::mpsc::channel();
        let (changed, changes) = std::sync::mpsc::channel();
        let monitor = Monitor::start(config, &Settings::default(), move |event| match event {
            Event::Alert(alert) => {
                let _ = sender.send(alert);
            }
            Event::Changed => {
                let _ = changed.send(());
            }
        })
        .unwrap();
        let wait = Duration::from_secs(10);
        let alert = events.recv_timeout(wait).unwrap();
        let AlertKind::RunsOut { at } = alert.kind else {
            panic!("{alert:?}");
        };
        // 40분에 25%를 썼으므로 남은 15%는 24분이면 다 쓴다.
        assert!((at - now - 24 * 60).abs() < 60, "{}", at - now);

        std::fs::write(dir.path().join("signed-out"), "").unwrap();
        monitor.refresh();
        wait_until("로그아웃 상태 표시", || {
            let shown = monitor.snapshots();
            shown.iter().any(|s| s.reason == Some(Reason::NotSignedIn))
        });
        let long = crate::alerts::Failing {
            total: 3600,
            to_do: 3600,
        };
        // 화면의 최근 알림도 다시 읽게 해야 한다.
        while changes.try_recv().is_ok() {}
        let id = "claude-code".to_owned();
        monitor.shared.lock().alerts.failing.insert(id, long);
        assert!(changes.recv_timeout(wait).is_ok());
        let alert = events.recv_timeout(wait).unwrap();
        assert_eq!(alert.kind, AlertKind::Stopped(Reason::NotSignedIn));
        let recent = monitor.recent_alerts();
        assert_eq!((recent.len(), &recent[0].alert), (2, &alert));
        assert_eq!(recent[0].phone, None);
        assert!(events.recv_timeout(Duration::from_millis(2500)).is_err());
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
        let host = base.replace("http://", "");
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
        settings.phone_app = PhoneApp::Ntfy;
        settings.phone_topic = Some("ai-test".into());
        monitor.apply(&settings);
        let wait = Duration::from_secs(10);
        let request = requests.recv_timeout(wait).unwrap().to_lowercase();
        assert!(request.starts_with("post /ai-test "), "{request}");
        assert!(request.contains(&format!("\nat: {reset}")), "{request}");
        // 시험용 서버의 포트와 초기화 시각에는 우연히 84가 들어갈 수 있다.
        let rest = request.replace(&host, "").replace(&reset.to_string(), "");
        assert!(
            !rest.contains("claude") && !rest.contains("84"),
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

        let mut state = monitor.shared.lock();
        let status = state.queue_for_phone(Some(reset), reset + 60);
        assert_eq!(status, Some(PhoneStatus::Scheduled));
        assert_eq!(state.phone.unsent_since, None, "맡긴 것을 또 보내려 함");
    }

    #[cfg(unix)]
    #[test]
    fn telegram_is_told_after_the_reset_and_again_if_it_failed() {
        use crate::phone::telegram::{SECRET, tests::TOKEN};
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("claude");
        let reset = unix_now() + 7200;
        let at = |secs| jiff::Timestamp::from_second(secs).unwrap();
        let script = format!(
            r#"#!/bin/sh
            cd "$(dirname "$0")"
            usage() {{ echo '{{"type":"assistant","usage_report":{{"rate_limits":{{"limits":[{{"kind":"session","group":"session","percent":'$1',"resets_at":"'$2'","scope":null}}]}}}}}}'; }}
            case "$1" in
            auth) echo '{{"loggedIn":true,"authMethod":"claude.ai"}}';;
            *) [ -e reset ] && usage 2 {} || usage 84 {};;
            esac
        "#,
            at(reset + 18_000),
            at(reset)
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (base, requests) = server(vec![
            ("500 Internal Server Error", String::new()),
            ("200 OK", r#"{"ok":true,"result":{}}"#.to_owned()),
        ]);
        let mut config = Config::from_env().unwrap();
        config.data_dir = dir.path().join("data");
        config.locator = Locator::only(dir.path());
        config.phone_base = Some(base);
        config.secret = |name| ApiKey::parse(&format!("{TOKEN}/42")).filter(|_| name == SECRET);

        let mut settings = Settings {
            phone_alerts: true,
            phone_app: PhoneApp::Telegram,
            ..Settings::default()
        };
        let monitor = Monitor::start(config, &settings, |_| {}).unwrap();
        monitor.test_phone().unwrap();
        settings.telegram_bot = Some("my_usage_bot".into());
        monitor.apply(&settings);
        let used = |percent| {
            monitor.snapshots().iter().any(|s| {
                let window = s.windows.first();
                window.is_some_and(|w| w.used_percent == Some(percent))
            })
        };
        wait_until("첫 조회", || used(84.0));
        thread::sleep(Duration::from_millis(1200));
        assert!(requests.try_recv().is_err(), "초기화되기 전에 보냄");

        std::fs::write(dir.path().join("reset"), "").unwrap();
        monitor.refresh();
        let wait = Duration::from_secs(10);
        let expected = format!("POST /bot{TOKEN}/sendMessage ");
        assert!(requests.recv_timeout(wait).unwrap().starts_with(&expected));
        let retry_at = || monitor.shared.lock().phone.retry_at;
        wait_until("실패 기록", || retry_at() > 0);
        monitor.shared.lock().phone.retry_at = 0;
        let request = requests.recv_timeout(wait).unwrap();
        assert!(request.contains("chat_id=42&text=AI"), "{request}");
        assert!(!request.to_lowercase().contains("claude"), "{request}");
        wait_until("보낸 기록", || {
            monitor.shared.lock().phone.unsent_since.is_none()
        });
        thread::sleep(Duration::from_millis(1200));
        assert!(requests.try_recv().is_err(), "같은 초기화를 두 번 알림");
    }

    #[cfg(unix)]
    #[test]
    fn telegram_is_not_told_about_resets_from_hours_ago() {
        use crate::phone::telegram::tests::TOKEN;
        use std::os::unix::fs::PermissionsExt;
        // 위젯이 꺼진 사이 두 도구의 한도가 초기화됐다. 도구마다 따로 조회하므로 알림도 따로 나간다.
        let told = |hours_ago: i64| {
            let dir = tempfile::tempdir().unwrap();
            let now = unix_now();
            let (ended, next) = (now - hours_ago * 3600 - 60, now + 7200);
            let iso = jiff::Timestamp::from_second(next).unwrap();
            let claude = format!(
                r#"case "$1" in
                auth) echo '{{"loggedIn":true,"authMethod":"claude.ai"}}';;
                *) echo '{{"type":"assistant","usage_report":{{"rate_limits":{{"limits":[{{"kind":"session","group":"session","percent":2,"resets_at":"{iso}","scope":null}}]}}}}}}';;
                esac"#
            );
            let codex = format!(
                r#"sleep 1; while read -r line; do case "$line" in *rateLimits*)
                id=$(echo "$line" | sed 's/.*"id":\([0-9]*\).*/\1/')
                echo '{{"id":'$id',"result":{{"rateLimits":{{"primary":{{"usedPercent":3,"windowDurationMins":300,"resetsAt":{next}}}}}}}}}';;
                *'"id"'*) echo '{{"id":'$(echo "$line" | sed 's/.*"id":\([0-9]*\).*/\1/')',"result":{{}}}}';; esac; done"#
            );
            for (name, script) in [("claude", claude), ("codex", codex)] {
                let path = dir.path().join(name);
                std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            let data = dir.path().join("data");
            std::fs::create_dir(&data).unwrap();
            let period = format!(r#"{{"used":85,"resets_at":{ended}}}"#);
            let record = format!(
                r#"{{"periods":{{"claude-code/five_hour":{period},"codex/codex:300":{{"used":85,"resets_at":{}}}}}}}"#,
                ended - 600
            );
            std::fs::write(data.join("alerts.json"), record).unwrap();

            let ok = || ("200 OK", r#"{"ok":true,"result":{}}"#.to_owned());
            let (base, requests) = server(vec![ok(), ok()]);
            let mut config = Config::from_env().unwrap();
            config.data_dir = data;
            config.locator = Locator::only(dir.path());
            config.phone_base = Some(base);
            config.secret = |_| ApiKey::parse(&format!("{TOKEN}/42"));
            let settings = Settings {
                phone_alerts: true,
                phone_app: PhoneApp::Telegram,
                telegram_bot: Some("my_usage_bot".into()),
                ..Settings::default()
            };
            let on_screen = Arc::new(Mutex::new(0));
            let count = Arc::clone(&on_screen);
            let monitor = Monitor::start(config, &settings, move |event| {
                if matches!(event, Event::Alert(_)) {
                    *count.lock().unwrap() += 1;
                }
            })
            .unwrap();
            wait_until("두 도구의 초기화 알림", || {
                *on_screen.lock().unwrap() == 2
            });
            thread::sleep(Duration::from_millis(1500));
            let shown = monitor.recent_alerts();
            let phone: Vec<_> = shown.iter().filter_map(|sent| sent.phone).collect();
            drop(monitor);
            (requests.try_iter().count(), phone)
        };
        let just_now = (2, vec![PhoneStatus::Sent; 2]);
        assert_eq!(told(0), just_now, "방금 초기화된 것은 알린다");
        let too_old = (0, vec![PhoneStatus::TooOld; 2]);
        assert_eq!(told(5), too_old, "몇 시간 전의 소식을 방금 일처럼 알림");
    }

    #[test]
    fn a_failed_message_is_given_up_an_hour_after_the_reset() {
        use crate::phone::telegram::tests::TOKEN;
        let dir = tempfile::tempdir().unwrap();
        let (base, requests) = server(vec![("500 Internal Server Error", String::new())]);
        let mut config = Config::from_env().unwrap();
        config.data_dir = dir.path().join("data");
        config.locator = Locator::only(dir.path());
        config.phone_base = Some(base);
        config.secret = |_| ApiKey::parse(&format!("{TOKEN}/42"));
        let settings = Settings {
            phone_alerts: true,
            telegram_bot: Some("my_usage_bot".into()),
            ..Settings::default()
        };
        let monitor = Monitor::start(config, &settings, |_| {}).unwrap();
        let shared = &monitor.shared;
        let now = unix_now();
        let alert = reset_alert(now - 50 * 60);
        let phone = || monitor.recent_alerts().first().and_then(|sent| sent.phone);
        {
            let mut state = shared.lock();
            state.record(&[alert], now);
            shared.tell_phone(&mut state, now);
        }
        assert_eq!(phone(), Some(PhoneStatus::Sending));
        requests.recv_timeout(Duration::from_secs(10)).unwrap();
        wait_until("실패 기록", || shared.lock().phone.retry_at > 0);
        let unsent = |now| {
            let mut state = shared.lock();
            state.record(&[], now);
            state.phone.unsent_since.is_some()
        };
        assert!(unsent(now + 60), "한 시간이 되기 전에 그만둠");
        assert!(
            !unsent(now + 11 * 60),
            "초기화된 지 한 시간이 넘었는데 또 보냄"
        );
        assert_eq!(phone(), Some(PhoneStatus::Failed));
    }

    #[test]
    fn limits_that_reset_together_are_told_once_in_any_order() {
        use PhoneStatus::{Failed, Sending, Sent};
        let dir = tempfile::tempdir().unwrap();
        let mut config = Config::from_env().unwrap();
        config.data_dir = dir.path().join("data");
        config.locator = Locator::only(dir.path());
        config.phone_base = Some("http://127.0.0.1:9".into());
        config.secret = |_| None;
        let settings = Settings {
            phone_alerts: true,
            telegram_bot: Some("my_usage_bot".into()),
            ..Settings::default()
        };
        let monitor = Monitor::start(config, &settings, |_| {}).unwrap();
        let mut state = monitor.shared.lock();
        let now = unix_now();
        let (first, second) = (now - 1200, now - 600);
        for at in [first, second] {
            state.record(&[reset_alert(at)], now);
            assert_eq!(state.phone.unsent_since.take(), Some(at));
            state.recent.finish_sending(Sent);
        }
        // 다른 도구에서 늦게 확인했다. 그사이 한 시간이 지났어도 이미 보낸 소식이다.
        state.record(&[reset_alert(first)], now + 60);
        state.record(&[reset_alert(second)], second + PHONE_GIVE_UP_SECS + 60);
        assert_eq!(
            state.phone.unsent_since, None,
            "이미 보낸 소식을 또 보내려 함"
        );

        // 끝내 보내지 못한 소식이 있을 때 새로 초기화되면 새 소식만 보낸다.
        let third = now + 60;
        state.record(&[reset_alert(third)], third);
        let later = third + PHONE_GIVE_UP_SECS + 1;
        state.record(&[reset_alert(later)], later);
        let phone = state.recent.list().into_iter().map(|sent| sent.phone);
        let expected = [Sending, Failed, Sent, Sent, Sent, Sent].map(Some);
        assert_eq!(phone.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn api_history_restarts_when_the_budget_or_key_changes() {
        let dir = tempfile::tempdir().unwrap();
        let page = |spent| ("200 OK", openai_page(spent, "null"));
        let (base, requests) = server(vec![page(40.0), page(40.0), page(40.0), page(5.0)]);
        let mut config = Config::from_env().unwrap();
        config.data_dir = dir.path().to_owned();
        config.locator = Locator::only(dir.path());
        config.secret = |_| ApiKey::parse("test-key");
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
