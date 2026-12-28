//! Claude Code. `claude auth status --json`과 `claude -p /usage`의 출력을 해석한다.
//! 문서: https://code.claude.com/docs/en/agent-sdk/typescript (`SDKUsageReport`)

use serde::Deserialize;

use super::Provider;
use crate::number;
use crate::snapshot::{Credits, Period, Reason, Source, Unit, UsageSnapshot, UsageWindow};

const PROVIDER: Provider = Provider::ClaudeCode;

/// `auth status` 출력에는 이메일과 조직도 들어 있다. 필요한 것만 읽고 나머지는 버린다.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Auth {
    logged_in: bool,
    auth_method: Option<String>,
    subscription_type: Option<String>,
}

impl Auth {
    pub fn parse(stdout: &str) -> Option<Self> {
        serde_json::from_str(stdout).ok()
    }

    pub fn is_logged_in(&self) -> bool {
        self.logged_in
    }

    fn is_subscription(&self) -> bool {
        self.auth_method.as_deref() == Some("claude.ai")
    }
}

pub fn signed_out() -> UsageSnapshot {
    UsageSnapshot::failed(PROVIDER, Source::Cli, Reason::NotSignedIn)
}

#[derive(Deserialize)]
struct Line {
    usage_report: Option<Report>,
}

#[derive(Deserialize)]
struct Report {
    rate_limits: Option<RateLimits>,
}

#[derive(Deserialize)]
struct RateLimits {
    limits: Option<Vec<Limit>>,
    extra_usage: Option<ExtraUsage>,
}

#[derive(Deserialize)]
struct Limit {
    kind: String,
    group: String,
    percent: f64,
    resets_at: Option<String>,
    scope: Option<Scope>,
}

#[derive(Deserialize)]
struct Scope {
    model: Option<Named>,
    surface: Option<Named>,
}

#[derive(Deserialize)]
struct Named {
    display_name: String,
}

#[derive(Deserialize)]
struct ExtraUsage {
    is_enabled: bool,
    monthly_limit: Option<f64>,
    used_credits: Option<f64>,
    currency: Option<String>,
}

/// `claude -p /usage --output-format stream-json`의 출력을 해석한다.
pub fn parse_usage(auth: &Auth, stdout: &str, observed_at: i64) -> UsageSnapshot {
    let failed = |reason| {
        UsageSnapshot::failed(PROVIDER, Source::Cli, reason)
            .with_plan(auth.subscription_type.clone())
    };

    let mut report = None;
    for line in stdout
        .lines()
        .filter(|line| line.contains("\"usage_report\""))
    {
        match serde_json::from_str::<Line>(line) {
            Ok(line) => report = line.usage_report.or(report),
            Err(_) => return failed(Reason::ParseFailed),
        }
    }

    let Some(report) = report else {
        // 구독 계정인데 보고서가 없으면 이 기능이 없던 버전이다.
        return failed(if auth.is_subscription() {
            Reason::CliOutdated
        } else {
            Reason::PlanUnsupported
        });
    };
    let Some(RateLimits {
        limits: Some(limits),
        extra_usage,
    }) = report.rate_limits
    else {
        return failed(Reason::PollFailed);
    };
    if limits.is_empty() {
        return failed(Reason::PlanUnsupported);
    }

    UsageSnapshot::measured(
        PROVIDER,
        Source::Cli,
        observed_at,
        limits.into_iter().map(window).collect(),
    )
    .with_plan(auth.subscription_type.clone())
    .with_credits(extra_usage.and_then(credits))
}

fn window(limit: Limit) -> UsageWindow {
    let scope = limit
        .scope
        .and_then(|scope| scope.model.or(scope.surface))
        .map(|named| named.display_name);
    // statusline과 같은 ID를 써야 두 소스의 이력이 이어진다.
    let kind = match limit.kind.as_str() {
        "session" => "five_hour",
        "weekly_all" => "seven_day",
        other => other,
    };
    UsageWindow {
        id: match &scope {
            Some(scope) => format!("{kind}:{scope}"),
            None => kind.to_owned(),
        },
        group: scope,
        window_minutes: match limit.group.as_str() {
            "session" => Some(300),
            "weekly" => Some(10_080),
            _ => None,
        },
        used_percent: Some(number::percent(limit.percent)),
        resets_at: limit.resets_at.as_deref().and_then(number::epoch_from_iso),
        disabled: false,
    }
}

fn credits(extra: ExtraUsage) -> Option<Credits> {
    // 금액은 통화의 최소 단위로 온다. 달러가 아니면 소수 자릿수를 알 수 없어 표시하지 않는다.
    if !extra.is_enabled || extra.currency.as_deref() != Some("USD") {
        return None;
    }
    Some(Credits {
        unit: Unit::Usd,
        used: extra.used_credits.and_then(number::money_from_cents),
        limit: extra.monthly_limit.and_then(number::money_from_cents),
        balance: None,
        // 한도가 null이어도 무제한이라는 뜻은 아니다.
        unlimited: false,
        estimated: false,
        period: Some(Period::Monthly),
    })
}
