//! 도구가 statusline 명령에 넘겨주는 JSON을 해석하고 파일로 주고받는다.
//!
//! 터미널에서 도구를 쓰는 동안 CLI 조회보다 빨리 값을 얻는 보조 수단이다.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::{fs, mem};

use serde::Deserialize;

use crate::file;
use crate::number;
use crate::provider::{Provider, antigravity};
use crate::snapshot::{Credits, Period, Reason, Source, Unit, UsageSnapshot, UsageWindow};

/// 같은 기간인데도 리셋 시각이 조금씩 다르게 올 수 있어 허용하는 차이.
const SAME_WINDOW_SECS: i64 = 60;

/// 저장할 값이 없으면 `status`가 `Unavailable`이나 `Error`인 스냅샷을 돌려준다.
pub fn parse(provider: Provider, input: &str, observed_at: i64) -> UsageSnapshot {
    let parsed = match provider {
        Provider::ClaudeCode => parse_claude_code(input, observed_at),
        Provider::Antigravity => parse_antigravity(input, observed_at),
        Provider::Codex | Provider::OpenAiApi | Provider::ClaudeApi => {
            return failed(provider, Reason::PlanUnsupported);
        }
    };
    match parsed {
        Ok(snapshot) if snapshot.windows.is_empty() => failed(provider, Reason::NoDataYet),
        Ok(snapshot) => snapshot,
        Err(_) => failed(provider, Reason::ParseFailed),
    }
}

fn failed(provider: Provider, reason: Reason) -> UsageSnapshot {
    UsageSnapshot::failed(provider, Source::Statusline, reason)
}

#[derive(Deserialize)]
struct ClaudeInput {
    #[serde(default)]
    rate_limits: ClaudeLimits,
}

#[derive(Default, Deserialize)]
struct ClaudeLimits {
    five_hour: Option<ClaudeWindow>,
    seven_day: Option<ClaudeWindow>,
    spend_limit: Option<SpendLimit>,
}

#[derive(Deserialize)]
struct ClaudeWindow {
    used_percentage: f64,
    resets_at: Option<i64>,
}

#[derive(Deserialize)]
struct SpendLimit {
    #[serde(flatten)]
    window: ClaudeWindow,
    used_usd: Option<f64>,
    limit_usd: Option<f64>,
    period: Option<String>,
}

fn parse_claude_code(input: &str, observed_at: i64) -> serde_json::Result<UsageSnapshot> {
    let limits = serde_json::from_str::<ClaudeInput>(input)?.rate_limits;
    let window = |id: &str, minutes, window: ClaudeWindow| UsageWindow {
        id: id.to_owned(),
        group: None,
        window_minutes: minutes,
        used_percent: Some(number::percent(window.used_percentage)),
        resets_at: window.resets_at.and_then(number::epoch),
        disabled: false,
    };

    let mut windows = Vec::new();
    windows.extend(limits.five_hour.map(|w| window("five_hour", Some(300), w)));
    windows.extend(
        limits
            .seven_day
            .map(|w| window("seven_day", Some(10_080), w)),
    );
    let mut credits = None;
    if let Some(spend) = limits.spend_limit {
        windows.push(window("spend_limit", None, spend.window));
        credits = spend.used_usd.and_then(number::money).map(|used| Credits {
            unit: Unit::Usd,
            used: Some(used),
            limit: spend.limit_usd.and_then(number::money),
            balance: None,
            unlimited: false,
            estimated: true,
            period: match spend.period.as_deref() {
                Some("daily") => Some(Period::Daily),
                Some("weekly") => Some(Period::Weekly),
                Some("monthly") => Some(Period::Monthly),
                _ => None,
            },
        });
    }
    Ok(UsageSnapshot::measured(
        Provider::ClaudeCode,
        Source::Statusline,
        observed_at,
        windows,
    )
    .with_credits(credits))
}

#[derive(Deserialize)]
struct AntigravityInput {
    #[serde(default)]
    quota: BTreeMap<String, antigravity::Bucket>,
    plan_tier: Option<String>,
}

fn parse_antigravity(input: &str, observed_at: i64) -> serde_json::Result<UsageSnapshot> {
    let input: AntigravityInput = serde_json::from_str(input)?;
    let windows = input
        .quota
        .into_iter()
        .map(|(id, bucket)| antigravity::window(id, None, bucket))
        .collect();
    Ok(UsageSnapshot::measured(
        Provider::Antigravity,
        Source::Statusline,
        observed_at,
        windows,
    )
    .with_plan(input.plan_tier))
}

fn path(data_dir: &Path, provider: Provider) -> PathBuf {
    data_dir
        .join("statusline")
        .join(format!("{}.json", provider.id()))
}

pub(crate) fn read(data_dir: &Path, provider: Provider) -> Option<UsageSnapshot> {
    serde_json::from_str(&fs::read_to_string(path(data_dir, provider)).ok()?).ok()
}

/// 이미 저장된 값과 합쳐 저장한다. 달라진 것이 없으면 파일을 건드리지 않는다.
pub fn record(data_dir: &Path, provider: Provider, snapshot: UsageSnapshot) -> io::Result<()> {
    let previous = read(data_dir, provider);
    let merged = match previous.clone() {
        Some(previous) => merge(previous, snapshot),
        None => snapshot,
    };
    if previous.as_ref() == Some(&merged) {
        return Ok(());
    }

    file::replace(&path(data_dir, provider), &serde_json::to_vec(&merged)?)
}

/// 여러 세션이 번갈아 저장한다. 가만히 있던 세션은 마지막으로 받은 옛 값을 다시 보내는데,
/// 입력에는 측정 시각이 없다. 한 기간 안에서 사용률은 줄지 않으므로 더 큰 값을 최신으로 본다.
fn merge(previous: UsageSnapshot, mut next: UsageSnapshot) -> UsageSnapshot {
    let now = next.observed_at.unwrap_or_default();
    let mut windows = mem::take(&mut next.windows);
    for old in &previous.windows {
        match windows.iter_mut().find(|new| new.id == old.id) {
            Some(new) if is_newer(old, new) => *new = old.clone(),
            Some(_) => {}
            None if old.resets_at.is_some_and(|resets_at| resets_at > now) => {
                windows.push(old.clone());
            }
            None => {}
        }
    }
    next.windows = windows;

    let unchanged = next.credits == previous.credits
        && next.windows.len() == previous.windows.len()
        && next.windows.iter().all(|w| previous.windows.contains(w));
    // 같은 값을 다시 받은 것은 새 측정이라고 볼 수 없으므로 측정 시각을 그대로 둔다.
    if unchanged { previous } else { next }
}

/// `old`가 `new`보다 나중 상태인지. 사용률은 한 기간 안에서 줄지 않는다는 점을 이용한다.
pub(crate) fn is_newer(old: &UsageWindow, new: &UsageWindow) -> bool {
    let (Some(old_reset), Some(new_reset)) = (old.resets_at, new.resets_at) else {
        return false;
    };
    if (old_reset - new_reset).abs() <= SAME_WINDOW_SECS {
        old.used_percent > new.used_percent
    } else {
        old_reset > new_reset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_738_420_000;
    const RESET: i64 = 1_738_425_600;

    fn five_hour(percent: f64, resets_at: i64, observed_at: i64) -> UsageSnapshot {
        let input = format!(
            r#"{{"rate_limits":{{"five_hour":{{"used_percentage":{percent},"resets_at":{resets_at}}}}}}}"#
        );
        parse(Provider::ClaudeCode, &input, observed_at)
    }

    fn after(steps: &[UsageSnapshot]) -> (Option<f64>, Option<i64>) {
        let dir = tempfile::tempdir().unwrap();
        for step in steps {
            record(dir.path(), Provider::ClaudeCode, step.clone()).unwrap();
        }
        let stored = read(dir.path(), Provider::ClaudeCode).unwrap();
        (stored.windows[0].used_percent, stored.observed_at)
    }

    #[test]
    fn idle_session_cannot_roll_back_a_newer_value() {
        let steps = [five_hour(30.0, RESET, T), five_hour(10.0, RESET, T + 60)];
        assert_eq!(after(&steps), (Some(30.0), Some(T)));
    }

    #[test]
    fn repeated_value_does_not_look_freshly_measured() {
        let steps = [five_hour(30.0, RESET, T), five_hour(30.0, RESET, T + 60)];
        assert_eq!(after(&steps), (Some(30.0), Some(T)));
    }

    #[test]
    fn next_window_replaces_a_higher_value() {
        let next = RESET + 5 * 3600;
        let steps = [five_hour(90.0, RESET, T), five_hour(2.0, next, RESET + 60)];
        assert_eq!(after(&steps), (Some(2.0), Some(RESET + 60)));
    }

    #[test]
    fn malformed_input_is_reported_not_guessed() {
        for input in [
            "",
            "3",
            r#"{"rate_limits":{"five_hour":{"used_percentage":"많음"}}}"#,
        ] {
            let snapshot = parse(Provider::ClaudeCode, input, T);
            assert_eq!(snapshot.reason, Some(Reason::ParseFailed), "{input}");
        }
    }
}
