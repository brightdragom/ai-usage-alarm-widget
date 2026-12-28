//! 실제 실행 파일을 statusline처럼 실행해 확인한다.
#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use usage_core::StatuslineConnector;

const INPUT: &str = r#"{"session_id":"secret-session","cwd":"/secret/path","rate_limits":{"five_hour":{"used_percentage":23.5,"resets_at":4000000000}}}"#;

fn bridge(data_dir: &Path, args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_usage-bridge"))
        .args(args)
        .env("AI_USAGE_WIDGET_DATA_DIR", data_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

fn saved(data_dir: &Path) -> Option<String> {
    std::fs::read_to_string(data_dir.join("statusline/claude-code.json")).ok()
}

#[test]
fn saves_usage_without_session_details() {
    let dir = tempfile::tempdir().unwrap();
    let output = bridge(dir.path(), &["claude-code"], INPUT);
    assert!(output.status.success());
    assert!(output.stdout.is_empty());

    let text = saved(dir.path()).unwrap();
    assert!(!text.contains("secret"));
    let snapshot: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(snapshot["windows"][0]["usedPercent"], 23.5);
}

#[test]
fn passes_input_output_and_exit_code_through_to_the_original_command() {
    let dir = tempfile::tempdir().unwrap();
    let output = bridge(
        dir.path(),
        &["claude-code", "--then", "cat; echo warn >&2; exit 7"],
        INPUT,
    );
    assert_eq!(output.stdout, INPUT.as_bytes());
    assert_eq!(output.stderr, b"warn\n");
    assert_eq!(output.status.code(), Some(7));
    assert!(saved(dir.path()).is_some());
}

#[test]
fn original_command_still_runs_when_saving_fails() {
    let dir = tempfile::tempdir().unwrap();
    let blocked = dir.path().join("file");
    std::fs::write(&blocked, "").unwrap();
    let output = bridge(&blocked, &["claude-code", "--then", "echo kept"], INPUT);
    assert_eq!(output.stdout, b"kept\n");
    assert!(output.status.success());
    assert!(!output.stderr.is_empty());
}

#[test]
fn input_without_usage_keeps_the_last_value() {
    let dir = tempfile::tempdir().unwrap();
    bridge(dir.path(), &["claude-code"], INPUT);
    let before = saved(dir.path());
    for input in [r#"{"session_id":"new"}"#, "", "not json"] {
        assert!(bridge(dir.path(), &["claude-code"], input).status.success());
    }
    assert_eq!(saved(dir.path()), before);
}

#[test]
fn rejects_unknown_arguments() {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        &[][..],
        &["codex"],
        &["claude-code", "--then"],
        &["claude-code", "extra"],
    ] {
        assert_eq!(
            bridge(dir.path(), args, INPUT).status.code(),
            Some(2),
            "{args:?}"
        );
    }
}

/// 앱이 설정 파일에 넣은 명령을 Claude Code처럼 셸로 실행해 본다.
#[test]
fn connected_command_works_in_a_shell() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("AI Usage Widget.app");
    std::fs::create_dir(&folder).unwrap();
    let installed = folder.join("usage-bridge");
    std::fs::copy(env!("CARGO_BIN_EXE_usage-bridge"), &installed).unwrap();
    let settings = dir.path().join("settings.json");
    let original =
        r#"{"statusLine":{"type":"command","command":"printf '%s' \"it's mine\"; exit 4"}}"#;
    std::fs::write(&settings, original).unwrap();

    StatuslineConnector::with_settings(settings.clone(), installed)
        .unwrap()
        .connect()
        .unwrap();
    let connected: Value =
        serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    let mut shell = Command::new("sh")
        .args(["-c", connected["statusLine"]["command"].as_str().unwrap()])
        .env("AI_USAGE_WIDGET_DATA_DIR", dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    shell
        .stdin
        .take()
        .unwrap()
        .write_all(INPUT.as_bytes())
        .unwrap();
    let output = shell.wait_with_output().unwrap();
    assert_eq!(output.stdout, b"it's mine");
    assert_eq!(output.status.code(), Some(4));
    assert!(saved(dir.path()).is_some());
}
