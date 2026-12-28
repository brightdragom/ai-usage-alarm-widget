//! Rust 타입이 `contracts/`의 스키마와 어긋나지 않는지 확인한다.

// clippy.toml의 테스트 예외는 `#[test]` 함수에만 적용되고 아래 도우미 함수에는 적용되지 않는다.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use usage_core::{HistorySeries, Period, Reason, Settings, Source, Status, Unit, UsageSnapshot};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn json_files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(json_files(&path));
        } else if path.extension().is_some_and(|ext| ext == "json") {
            found.push(path);
        }
    }
    assert!(!found.is_empty(), "{}에 JSON이 없음", dir.display());
    found
}

/// 34와 34.0은 같은 JSON 숫자이므로 비교 전에 실수로 맞춘다.
fn normalized(value: Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => items.into_iter().map(normalized).collect(),
        Value::Object(map) => map.into_iter().map(|(k, v)| (k, normalized(v))).collect(),
        other => other,
    }
}

fn assert_round_trips<T: DeserializeOwned + Serialize>(expected: Value, path: &Path) {
    let parsed: T = serde_json::from_value(expected.clone())
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let actual = serde_json::to_value(parsed).unwrap();
    assert_eq!(
        normalized(actual),
        normalized(expected),
        "{}",
        path.display()
    );
}

#[test]
fn valid_examples_round_trip() {
    for path in json_files(&root().join("contracts/examples/valid")) {
        assert_round_trips::<UsageSnapshot>(read(&path), &path);
    }
}

#[test]
fn fixture_expectations_round_trip() {
    for path in json_files(&root().join("fixtures")) {
        assert_round_trips::<UsageSnapshot>(read(&path)["expected"].clone(), &path);
    }
}

#[test]
fn rejects_unknown_fields_and_versions() {
    let valid = read(&root().join("contracts/examples/valid/not-installed.json"));

    let mut leaked = valid.clone();
    leaked["email"] = json!("developer@example.com");
    assert!(serde_json::from_value::<UsageSnapshot>(leaked).is_err());

    let mut future = valid;
    future["schemaVersion"] = json!(2);
    assert!(serde_json::from_value::<UsageSnapshot>(future).is_err());
}

fn assert_accepts_all<T: DeserializeOwned>(allowed: &Value, name: &str) {
    for value in allowed.as_array().unwrap().iter().filter(|v| !v.is_null()) {
        assert!(
            serde_json::from_value::<T>(value.clone()).is_ok(),
            "{name}: Rust 타입에 {value}가 없음"
        );
    }
}

#[test]
fn enums_cover_every_schema_value() {
    let schema = read(&root().join("contracts/usage-snapshot.schema.json"));
    let props = &schema["properties"];
    let credits = &props["credits"]["properties"];

    assert_accepts_all::<Source>(&props["source"]["enum"], "source");
    assert_accepts_all::<Status>(&props["status"]["enum"], "status");
    assert_accepts_all::<Reason>(&props["reason"]["enum"], "reason");
    assert_accepts_all::<Unit>(&credits["unit"]["enum"], "credits.unit");
    assert_accepts_all::<Period>(&credits["period"]["enum"], "credits.period");
}

#[test]
fn ipc_examples_round_trip() {
    let dir = root().join("contracts/examples");
    let history = dir.join("history.json");
    assert_round_trips::<Vec<HistorySeries>>(read(&history), &history);
    let settings = dir.join("settings.json");
    assert_round_trips::<Settings>(read(&settings), &settings);
}
