//! Codex. `codex app-server`의 `account/rateLimits/read` 응답을 해석한다.
//! 문서: https://github.com/openai/codex/tree/main/codex-rs/app-server

use std::collections::BTreeMap;

use serde::Deserialize;

use super::Provider;
use crate::number;
use crate::snapshot::{Credits, Period, Reason, Source, Unit, UsageSnapshot, UsageWindow};

const PROVIDER: Provider = Provider::Codex;
/// 플랜의 기본 한도. 다른 ID는 모델별 추가 한도다.
const MAIN_LIMIT: &str = "codex";

#[derive(Deserialize)]
struct Response {
    result: Option<RateLimitsResult>,
    error: Option<RpcError>,
}

#[derive(Deserialize)]
struct RpcError {
    message: String,
    data: Option<RpcErrorData>,
}

#[derive(Deserialize)]
struct RpcErrorData {
    reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RateLimitsResult {
    rate_limits: Limits,
    rate_limits_by_limit_id: Option<BTreeMap<String, Limits>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Limits {
    limit_name: Option<String>,
    primary: Option<Window>,
    secondary: Option<Window>,
    credits: Option<CreditsStatus>,
    individual_limit: Option<SpendLimit>,
    plan_type: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Window {
    used_percent: f64,
    window_duration_mins: Option<u32>,
    resets_at: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreditsStatus {
    has_credits: bool,
    unlimited: bool,
    balance: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpendLimit {
    /// 오래된 서버는 생략하며, 그때는 크레딧이다.
    unit: Option<Unit>,
    /// 숫자이거나 "unlimited".
    limit: String,
    used: String,
    remaining_percent: f64,
    resets_at: i64,
}

/// JSON-RPC 응답 한 줄을 해석한다.
pub fn parse_response(line: &str, observed_at: i64) -> UsageSnapshot {
    let failed = |reason| UsageSnapshot::failed(PROVIDER, Source::Cli, reason);
    let result = match serde_json::from_str(line) {
        Ok(Response {
            error: Some(error), ..
        }) => return failed(error_reason(&error)),
        Ok(Response {
            result: Some(result),
            ..
        }) => result,
        _ => return failed(Reason::ParseFailed),
    };

    let mut by_id = result.rate_limits_by_limit_id.unwrap_or_default();
    let main = by_id.remove(MAIN_LIMIT).unwrap_or(result.rate_limits);
    let plan = main.plan_type.clone();
    let credits = credits(&main);
    let mut windows = windows(MAIN_LIMIT, main);
    for (id, limits) in by_id {
        windows.extend(self::windows(&id, limits));
    }

    if windows.is_empty() && credits.is_none() {
        return failed(Reason::PlanUnsupported).with_plan(plan);
    }
    UsageSnapshot::measured(PROVIDER, Source::Cli, observed_at, windows)
        .with_plan(plan)
        .with_credits(credits)
}

fn error_reason(error: &RpcError) -> Reason {
    let detail = error.data.as_ref().and_then(|data| data.reason.as_deref());
    if error.message.contains("authentication required") {
        Reason::NotSignedIn
    } else if detail == Some("usageUnavailable") {
        Reason::PlanUnsupported
    } else {
        Reason::PollFailed
    }
}

fn windows(limit_id: &str, limits: Limits) -> Vec<UsageWindow> {
    let group = limits.limit_name;
    let slots = [("primary", limits.primary), ("secondary", limits.secondary)];
    let mut windows: Vec<_> = slots
        .into_iter()
        .filter_map(|(slot, window)| Some((slot, window?)))
        .map(|(slot, window)| UsageWindow {
            // primary가 항상 5시간인 것은 아니다. 기간으로 구분하고, 기간이 없을 때만 자리를 쓴다.
            id: match window.window_duration_mins {
                Some(minutes) => format!("{limit_id}:{minutes}"),
                None => format!("{limit_id}:{slot}"),
            },
            group: group.clone(),
            window_minutes: window.window_duration_mins.filter(|minutes| *minutes > 0),
            used_percent: Some(number::percent(window.used_percent)),
            resets_at: window.resets_at.and_then(number::epoch),
            disabled: false,
        })
        .collect();

    // 한도가 없으면 remainingPercent는 의미 없는 100이므로 막대를 만들지 않는다.
    if let Some(spend) = limits
        .individual_limit
        .filter(|spend| number::decimal(&spend.limit).is_some())
    {
        windows.push(UsageWindow {
            id: format!("{limit_id}:spend_limit"),
            group,
            window_minutes: None,
            used_percent: Some(number::percent(100.0 - spend.remaining_percent)),
            resets_at: number::epoch(spend.resets_at),
            disabled: false,
        });
    }
    windows
}

fn credits(limits: &Limits) -> Option<Credits> {
    if let Some(spend) = &limits.individual_limit {
        return Some(Credits {
            unit: spend.unit.unwrap_or(Unit::Credit),
            used: number::decimal(&spend.used),
            limit: number::decimal(&spend.limit),
            balance: None,
            unlimited: spend.limit == "unlimited",
            estimated: false,
            period: Some(Period::Monthly),
        });
    }
    let status = limits.credits.as_ref()?;
    (status.has_credits || status.unlimited).then(|| Credits {
        unit: Unit::Credit,
        used: None,
        limit: None,
        balance: status.balance.as_deref().and_then(number::decimal),
        unlimited: status.unlimited,
        estimated: false,
        period: None,
    })
}
