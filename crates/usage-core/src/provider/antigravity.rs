//! Antigravity(구 Gemini CLI). `agy usage --json`의 출력을 해석한다.
//! 문서: https://antigravity.google/docs/cli/commands/usage/

use serde::Deserialize;

use super::Provider;
use crate::number;
use crate::snapshot::{Reason, Source, UsageSnapshot, UsageWindow};

const PROVIDER: Provider = Provider::Antigravity;

#[derive(Deserialize)]
struct Report {
    status: Option<String>,
    command: Command,
}

#[derive(Deserialize)]
struct Command {
    data: Data,
}

#[derive(Deserialize)]
struct Data {
    groups: Vec<Group>,
}

#[derive(Deserialize)]
struct Group {
    name: Option<String>,
    buckets: Vec<GroupBucket>,
}

#[derive(Deserialize)]
struct GroupBucket {
    id: String,
    #[serde(flatten)]
    bucket: Bucket,
}

/// statusline과 `agy usage`가 공유하는 한도 하나.
#[derive(Deserialize)]
pub(crate) struct Bucket {
    remaining_fraction: Option<f64>,
    reset_time: Option<String>,
    #[serde(default)]
    disabled: bool,
}

/// 실패하면 stderr로만 이유를 알리고 종료 코드 1을 낸다.
pub fn parse_failure(stderr: &str) -> UsageSnapshot {
    let stderr = stderr.to_lowercase();
    let mentions = |phrases: &[&str]| phrases.iter().any(|phrase| stderr.contains(phrase));
    let reason = if mentions(&["sign in", "not logged in", "invalid_grant"]) {
        Reason::NotSignedIn
    } else if mentions(&[
        "unknown command",
        "unknown flag",
        "flag provided but not defined",
    ]) {
        Reason::CliOutdated
    } else {
        Reason::PollFailed
    };
    UsageSnapshot::failed(PROVIDER, Source::Cli, reason)
}

pub fn parse_usage(stdout: &str, observed_at: i64) -> UsageSnapshot {
    let failed = |reason| UsageSnapshot::failed(PROVIDER, Source::Cli, reason);
    let Ok(report) = serde_json::from_str::<Report>(stdout) else {
        return failed(Reason::ParseFailed);
    };
    if report.status.is_some_and(|status| status != "SUCCESS") {
        return failed(Reason::PollFailed);
    }

    let windows: Vec<_> = report
        .command
        .data
        .groups
        .into_iter()
        .flat_map(|group| {
            let name = group.name;
            group
                .buckets
                .into_iter()
                .map(move |item| window(item.id, name.clone(), item.bucket))
        })
        .collect();
    if windows.is_empty() {
        return failed(Reason::PlanUnsupported);
    }
    UsageSnapshot::measured(PROVIDER, Source::Cli, observed_at, windows)
}

/// `group`을 모르면 ID에서 기간을 뺀 앞부분을 쓴다 (예: `gemini-weekly` → `gemini`).
pub(crate) fn window(id: String, group: Option<String>, bucket: Bucket) -> UsageWindow {
    let (prefix, window_minutes) = if let Some(prefix) = id.strip_suffix("-weekly") {
        (Some(prefix), Some(10_080))
    } else if let Some(prefix) = id.strip_suffix("-5h") {
        (Some(prefix), Some(300))
    } else {
        (None, None)
    };
    UsageWindow {
        group: group.or_else(|| prefix.map(str::to_owned)),
        window_minutes,
        // 개수(remaining_amount)만 오면 전체량을 몰라 비율을 계산할 수 없다.
        used_percent: bucket
            .remaining_fraction
            .map(number::percent_from_remaining),
        resets_at: bucket
            .reset_time
            .as_deref()
            .and_then(number::epoch_from_iso),
        disabled: bucket.disabled,
        id,
    }
}
