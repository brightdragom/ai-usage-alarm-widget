//! API 종량제의 이번 달 지출액. 조직 관리자가 발급한 Admin 키로 조회한 응답을 해석한다.
//!
//! - OpenAI: https://developers.openai.com/api/reference (`GET /v1/organization/costs`)
//! - Claude: https://platform.claude.com/docs/en/manage-claude/usage-cost-analytics-api
//!
//! 두 API 모두 잔액은 알려주지 않는다. 사용자가 정한 월 예산과 비교할 뿐 "남은 돈"이라고 부르지 않는다.

use jiff::{Timestamp, ToSpan, tz::TimeZone};
use serde::Deserialize;

use super::Provider;
use crate::number;
use crate::snapshot::{Credits, Period, Reason, Source, Unit, UsageSnapshot, UsageWindow};

/// 상태 코드와 본문.
pub type Response = (u16, String);

/// 이번 달의 시작과 다음 달의 시작. 두 API 모두 UTC로 집계한다.
pub(crate) fn month(now: i64) -> Option<(i64, i64)> {
    let today = Timestamp::from_second(now)
        .ok()?
        .to_zoned_datetime(TimeZone::UTC);
    let start = today.first_of_month().ok()?.start_of_day().ok()?;
    let next = start.checked_add(1.month()).ok()?;
    Some((start.timestamp().as_second(), next.timestamp().as_second()))
}

#[derive(Default)]
struct Page {
    /// 달러.
    spent: f64,
    next: Option<String>,
    /// 이 시각까지의 지출이 반영됐다. 알려주지 않는 API는 `None`.
    refreshed_at: Option<i64>,
}

#[derive(Deserialize)]
struct OpenAiPage {
    data: Vec<OpenAiBucket>,
    next_page: Option<String>,
}

#[derive(Deserialize)]
struct OpenAiBucket {
    results: Vec<OpenAiResult>,
}

#[derive(Deserialize)]
struct OpenAiResult {
    amount: OpenAiAmount,
}

#[derive(Deserialize)]
struct OpenAiAmount {
    value: f64,
    currency: String,
}

#[derive(Deserialize)]
struct ClaudePage {
    data: Vec<ClaudeRow>,
    next_page: Option<String>,
    data_refreshed_at: Option<String>,
}

#[derive(Deserialize)]
struct ClaudeRow {
    cost: ClaudeCost,
}

#[derive(Deserialize)]
struct ClaudeCost {
    /// 센트 단위의 10진 문자열. 할인을 적용하고 크레딧을 빼기 전의 금액이다.
    amount: String,
    currency: String,
}

/// 해석할 수 없거나 달러가 아니면 `None`.
fn parse_page(provider: Provider, body: &str) -> Option<Page> {
    let mut page = Page::default();
    let is_usd = |currency: &str| currency.eq_ignore_ascii_case("usd");
    if provider == Provider::ClaudeApi {
        let parsed: ClaudePage = serde_json::from_str(body).ok()?;
        for ClaudeRow { cost } in parsed.data {
            let cents: f64 = is_usd(&cost.currency).then(|| cost.amount.parse().ok())??;
            page.spent += cents / 100.0;
        }
        page.next = parsed.next_page;
        page.refreshed_at = parsed
            .data_refreshed_at
            .and_then(|at| number::epoch_from_iso(&at));
    } else {
        let parsed: OpenAiPage = serde_json::from_str(body).ok()?;
        for OpenAiResult { amount } in parsed.data.into_iter().flat_map(|bucket| bucket.results) {
            page.spent += is_usd(&amount.currency).then_some(amount.value)?;
        }
        page.next = parsed.next_page;
    }
    Some(page)
}

/// 이어서 읽을 쪽이 있으면 그 표시.
pub(crate) fn next_page(provider: Provider, (status, body): &Response) -> Option<String> {
    (*status == 200).then(|| parse_page(provider, body))??.next
}

/// 모든 쪽의 응답을 합쳐 이번 달 지출을 만든다. `budget`은 사용자가 정한 월 예산(달러)이다.
pub fn parse(
    provider: Provider,
    responses: &[Response],
    budget: Option<f64>,
    now: i64,
) -> UsageSnapshot {
    let failed = |reason| UsageSnapshot::failed(provider, Source::AdminApi, reason);
    let mut spent = 0.0;
    let mut observed_at = now;
    for (status, body) in responses {
        let page = match status {
            200 => match parse_page(provider, body) {
                Some(page) => page,
                None => return failed(Reason::ParseFailed),
            },
            401 | 403 => return failed(Reason::NotSignedIn),
            429 => return failed(Reason::RateLimited),
            _ => return failed(Reason::PollFailed),
        };
        if provider == Provider::ClaudeApi {
            // 집계가 아직 없다는 뜻이다. 0달러라고 하면 안 쓴 것으로 오해한다.
            let Some(refreshed_at) = page.refreshed_at else {
                return failed(Reason::NoDataYet);
            };
            observed_at = observed_at.min(refreshed_at);
        }
        spent += page.spent;
    }
    let (Some(used), Some((_, next_month))) = (number::money(spent), month(now)) else {
        return failed(Reason::ParseFailed);
    };

    let budget = budget.filter(|budget| *budget > 0.0);
    let windows = budget.map(|budget| UsageWindow {
        id: "monthly_budget".to_owned(),
        group: None,
        window_minutes: None,
        used_percent: Some(number::percent(spent / budget * 100.0)),
        resets_at: Some(next_month),
        disabled: false,
    });
    UsageSnapshot::measured(
        provider,
        Source::AdminApi,
        observed_at,
        windows.into_iter().collect(),
    )
    .with_credits(Some(Credits {
        unit: Unit::Usd,
        used: Some(used),
        limit: budget.and_then(number::money),
        balance: None,
        unlimited: false,
        estimated: false,
        period: Some(Period::Monthly),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_follow_utc_and_handle_year_ends() {
        // 2026-12-31T23:59:59Z와 그 1초 뒤.
        assert_eq!(month(1_798_761_599), Some((1_796_083_200, 1_798_761_600)));
        assert_eq!(month(1_798_761_600), Some((1_798_761_600, 1_801_440_000)));
    }
}
