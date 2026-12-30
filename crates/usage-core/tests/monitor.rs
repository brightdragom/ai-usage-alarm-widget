//! 가짜 CLI로 백그라운드 조회 전체를 실제 시간으로 돌려 본다.
#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use usage_core::{
    AlertKind, Config, Event, Monitor, Provider, Settings, Status, log, parse_statusline,
    record_statusline, unix_now,
};

const WAIT: Duration = Duration::from_secs(10);

fn install(path: &Path, percent: u32) {
    let resets_at = unix_now() + 3600;
    let script = format!(
        r#"#!/bin/sh
case "$1" in
  auth) echo '{{"loggedIn":true,"authMethod":"claude.ai","subscriptionType":"pro"}}' ;;
  *) echo '{{"type":"assistant","usage_report":{{"rate_limits":{{"limits":[{{"kind":"session","group":"session","percent":{percent},"resets_at":"'$(date -u -d @{resets_at} +%Y-%m-%dT%H:%M:%SZ 2>/dev/null || date -u -r {resets_at} +%Y-%m-%dT%H:%M:%SZ)'","scope":null}}]}}}}}}' ;;
esac
"#
    );
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn polls_pushes_alerts_and_stops() {
    let dir = tempfile::tempdir().unwrap();
    let claude = dir.path().join("claude");
    install(&claude, 50);

    let mut config = Config::from_env().unwrap();
    config.data_dir = dir.path().join("data");
    log::open(&config.data_dir);
    let settings = Settings {
        hidden_providers: vec!["codex".into()],
        programs: BTreeMap::from([("claude-code".to_owned(), claude.clone())]),
        ..Settings::default()
    };
    let (sender, events) = mpsc::channel();
    let monitor = Monitor::start(config, &settings, move |event| {
        let _ = sender.send(event);
    })
    .unwrap();
    let used = || {
        let snapshots = monitor.snapshots();
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].status, Status::Ok);
        snapshots[0].windows[0].used_percent
    };

    assert!(matches!(events.recv_timeout(WAIT).unwrap(), Event::Changed));
    assert_eq!(used(), Some(50.0));

    // 조회한 뒤에 statusline으로 더 큰 값이 들어오면 2초 안에 반영한다.
    std::thread::sleep(Duration::from_millis(1100));
    let input = format!(
        r#"{{"rate_limits":{{"five_hour":{{"used_percentage":60,"resets_at":{}}}}}}}"#,
        unix_now() + 3600
    );
    let pushed = parse_statusline(Provider::ClaudeCode, &input, unix_now());
    record_statusline(&dir.path().join("data"), Provider::ClaudeCode, pushed).unwrap();
    assert!(matches!(
        events.recv_timeout(Duration::from_secs(2)).unwrap(),
        Event::Changed
    ));
    assert_eq!(used(), Some(60.0));

    install(&claude, 85);
    std::thread::sleep(Duration::from_millis(1100));
    monitor.refresh();
    assert!(matches!(events.recv_timeout(WAIT).unwrap(), Event::Changed));
    match events.recv_timeout(WAIT).unwrap() {
        Event::Alert(alert) => assert_eq!(alert.kind, AlertKind::Over(80)),
        event @ Event::Changed => panic!("{event:?}"),
    }
    let history = monitor.history("claude-code", 3600).unwrap();
    let values: Vec<_> = history[0].points.iter().map(|p| p.used_percent).collect();
    assert_eq!(values, [50.0, 60.0, 85.0]);

    let text = log::read().unwrap();
    for expected in [
        "설정: 조회 300초",
        "claude-code 프로그램 1: 읽음",
        "알림 claude-code/five_hour Over(80), 사용 85%, 리셋 ",
    ] {
        assert_eq!(text.matches(expected).count(), 1, "{expected}\n{text}");
    }
    let folder = dir.path().file_name().unwrap().to_str().unwrap();
    assert!(!text.contains(folder), "경로가 남음: {text}");
    println!("{text}");

    // Monitor를 버리면 이벤트 통로가 닫힌다. 스레드가 남아 있으면 시간 초과가 난다.
    drop(monitor);
    assert_eq!(
        events.recv_timeout(WAIT).unwrap_err(),
        mpsc::RecvTimeoutError::Disconnected
    );
}
