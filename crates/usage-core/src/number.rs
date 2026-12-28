//! 도구마다 다른 숫자와 시각 표기를 계약의 형식으로 바꾼다.

use jiff::Timestamp;

/// 이보다 이른 시각은 "리셋 예정 없음"을 뜻하는 0이나 빈 값으로 본다.
const EARLIEST_EPOCH: i64 = 1_000_000_000;
/// 이보다 크면 초가 아니라 밀리초다.
const MILLIS_THRESHOLD: i64 = 100_000_000_000;

/// 사용률. 소수 둘째 자리로 반올림하고, 부동소수점 오차로 생긴 음수는 0으로 맞춘다.
pub(crate) fn percent(value: f64) -> f64 {
    ((value * 100.0).round() / 100.0).max(0.0) + 0.0
}

/// 남은 비율(0~1)을 사용률로 바꾼다.
pub(crate) fn percent_from_remaining(fraction: f64) -> f64 {
    percent((1.0 - fraction) * 100.0)
}

pub(crate) fn epoch(value: i64) -> Option<i64> {
    let seconds = if value >= MILLIS_THRESHOLD {
        value / 1000
    } else {
        value
    };
    (seconds >= EARLIEST_EPOCH).then_some(seconds)
}

pub(crate) fn epoch_from_iso(text: &str) -> Option<i64> {
    let timestamp: Timestamp = text.parse().ok()?;
    epoch(timestamp.as_second())
}

/// 금액을 10진 문자열로 바꾼다. 센트 미만은 반올림한다.
pub(crate) fn money(value: f64) -> Option<String> {
    (value.is_finite() && value >= 0.0).then(|| percent(value).to_string())
}

/// 센트 단위 금액을 달러 문자열로 바꾼다.
pub(crate) fn money_from_cents(cents: f64) -> Option<String> {
    (cents.is_finite() && cents >= 0.0).then(|| format!("{:.2}", cents.round() / 100.0))
}

/// 도구가 문자열로 준 숫자. 숫자가 아니면 버린다.
pub(crate) fn decimal(text: &str) -> Option<String> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, "0"));
    let numeric = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    (numeric(whole) && numeric(fraction)).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_floating_point_noise() {
        assert_eq!(percent_from_remaining(0.86), 14.0);
        assert_eq!(percent_from_remaining(1.000_000_1).to_string(), "0");
        assert_eq!(money(314.120_000_01).as_deref(), Some("314.12"));
        assert_eq!(money_from_cents(1234.0).as_deref(), Some("12.34"));
    }

    #[test]
    fn reads_seconds_millis_and_iso() {
        assert_eq!(epoch(1_738_425_600), Some(1_738_425_600));
        assert_eq!(epoch(1_738_425_600_000), Some(1_738_425_600));
        assert_eq!(epoch(0), None);
        assert_eq!(
            epoch_from_iso("2025-02-01T16:00:00.250+00:00"),
            Some(1_738_425_600)
        );
        assert_eq!(epoch_from_iso("곧"), None);
    }

    #[test]
    fn rejects_text_that_is_not_a_number() {
        assert_eq!(decimal("18.40").as_deref(), Some("18.40"));
        assert_eq!(decimal("-3").as_deref(), Some("-3"));
        for text in ["unlimited", "", ".", "1e9", "1,000"] {
            assert_eq!(decimal(text), None, "{text}");
        }
    }
}
