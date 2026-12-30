//! 기록은 프로그램 전체가 함께 쓰므로 다른 시험과 섞이지 않게 따로 돌린다.
#![allow(clippy::unwrap_used)]

use std::{fs, thread};

use usage_core::log;

#[test]
fn a_panic_leaves_where_but_not_what() {
    log::write("열기 전");
    assert_eq!(log::read().unwrap(), "");

    let dir = tempfile::tempdir().unwrap();
    log::open(dir.path());
    log::catch_panics();
    let line = line!() + 1;
    let crashed = thread::spawn(|| panic!("someone@example.com의 값"));
    assert!(crashed.join().is_err());
    log::change("codex", "읽음");
    log::change("codex", "읽음");

    let text = log::read().unwrap();
    let lines: Vec<_> = text.lines().filter_map(|line| line.get(20..)).collect();
    assert_eq!(
        lines,
        [format!("패닉: log.rs:{line}").as_str(), "codex: 읽음"]
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("log.txt")).unwrap(),
        text
    );
}
