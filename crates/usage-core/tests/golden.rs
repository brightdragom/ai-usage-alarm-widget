//! `fixtures/`의 입력을 해석한 결과가 기대값과 같은지 확인한다.

// clippy.toml의 테스트 예외는 `#[test]` 함수에만 적용되고 아래 도우미 함수에는 적용되지 않는다.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;

use serde_json::Value;
use usage_core::{
    Provider, Settings, Source, UsageSnapshot, antigravity, claude_code, codex, parse_statusline,
    spend,
};

fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        // 도구는 JSON을 한 줄에 하나씩 출력한다. 픽스처에는 읽기 쉽게 배열로 적었다.
        Value::Array(lines) => lines.iter().map(|line| format!("{line}\n")).collect(),
        other => other.to_string(),
    }
}

fn parse(provider: Provider, source: Source, input: &Value, observed_at: i64) -> UsageSnapshot {
    if source == Source::Statusline {
        return parse_statusline(provider, &input.to_string(), observed_at);
    }
    match provider {
        Provider::OpenAiApi | Provider::ClaudeApi => {
            let responses = input["responses"].as_array().unwrap().iter();
            let responses: Vec<_> = responses
                .map(|response| {
                    let status = response["status"].as_u64().unwrap();
                    (u16::try_from(status).unwrap(), text(&response["body"]))
                })
                .collect();
            spend::parse(provider, &responses, input["budget"].as_f64(), observed_at)
        }
        Provider::ClaudeCode => {
            let auth = claude_code::Auth::parse(&text(&input["auth"])).unwrap();
            if auth.is_logged_in() {
                claude_code::parse_usage(&auth, &text(&input["usage"]), observed_at)
            } else {
                claude_code::signed_out()
            }
        }
        Provider::Codex => codex::parse_response(&input.to_string(), observed_at),
        Provider::Antigravity if input["exitCode"] == 0 => {
            antigravity::parse_usage(&text(&input["stdout"]), observed_at)
        }
        Provider::Antigravity => antigravity::parse_failure(&text(&input["stderr"])),
    }
}

#[test]
fn fixtures_parse_to_expected_snapshots() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let poll_interval = Settings::default().poll_interval_secs;
    let mut checked = 0;
    for provider in Provider::ALL {
        for entry in fs::read_dir(root.join(provider.id())).unwrap() {
            let path = entry.unwrap().path();
            let case: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
            let expected: UsageSnapshot = serde_json::from_value(case["expected"].clone()).unwrap();
            let observed_at = case["observedAt"].as_i64().unwrap();
            let now = case["now"].as_i64().unwrap();

            let parsed = parse(provider, expected.source, &case["input"], observed_at);
            let actual = parsed.at(now, poll_interval);
            assert_eq!(actual, expected, "{}", path.display());
            checked += 1;
        }
    }
    assert!(checked >= 20, "픽스처를 {checked}개만 찾음");
}
