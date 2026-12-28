//! 최근 속도가 이어지면 리셋 전에 한도를 다 쓰는지 계산한다.

use serde::{Deserialize, Serialize};

use crate::history::HistoryPoint;

const MIN_POINTS: usize = 3;
const MIN_SPAN_SECS: i64 = 30 * 60;
const MIN_LOOKBACK_SECS: i64 = 60 * 60;
const MAX_LOOKBACK_SECS: i64 = 24 * 60 * 60;
const SAME_PERIOD_SECS: i64 = 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Forecast {
    /// 리셋 전에 100%에 이르는 시각. 이르지 않으면 `None`.
    pub exhausts_at: Option<i64>,
    /// 리셋 시점의 예상 사용률. 100에서 멈춘다.
    pub percent_at_reset: f64,
}

/// `points`는 한도 하나의 측정값을 시간순으로 담는다. 근거가 부족하거나 이미 다 썼으면 `None`.
pub(crate) fn forecast(points: &[HistoryPoint], now: i64) -> Option<Forecast> {
    let last = points.last()?;
    let resets_at = last.resets_at.filter(|resets_at| *resets_at > now)?;
    if last.used_percent >= 100.0 {
        return None;
    }

    // 멀리 내다볼수록 길게 돌아본다. 7일 한도를 최근 한 시간의 속도로 예측하면 쉬는 시간을 무시하게 된다.
    let lookback = ((resets_at - last.observed_at) / 4).clamp(MIN_LOOKBACK_SECS, MAX_LOOKBACK_SECS);
    // 마지막 측정 뒤로 얼마나 더 썼는지 모른다. 돌아보는 길이에 비해 오래됐으면 예측하지 않는다.
    if now - last.observed_at > lookback / 4 {
        return None;
    }
    let recent = points.iter().rev().take_while(|point| {
        last.observed_at - point.observed_at <= lookback
            && point
                .resets_at
                .is_some_and(|other| (other - resets_at).abs() <= SAME_PERIOD_SECS)
    });
    let count = recent.clone().count();
    let first = recent.last()?;
    let span = last.observed_at - first.observed_at;
    if count < MIN_POINTS || span < MIN_SPAN_SECS {
        return None;
    }

    let per_sec = (last.used_percent - first.used_percent).max(0.0) / seconds(span);
    let at_reset = last.used_percent + per_sec * seconds(resets_at - last.observed_at);
    let exhausts_at = (at_reset >= 100.0).then(|| {
        #[allow(clippy::cast_possible_truncation)] // 리셋 시각보다 이르므로 i64 범위 안이다.
        let wait = ((100.0 - last.used_percent) / per_sec) as i64;
        last.observed_at + wait
    });
    Some(Forecast {
        exhausts_at,
        percent_at_reset: at_reset.min(100.0),
    })
}

/// 며칠 단위의 초는 `f64`로 정확히 나타낼 수 있다.
#[allow(clippy::cast_precision_loss)]
fn seconds(secs: i64) -> f64 {
    secs as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_738_420_000;
    const HOUR: i64 = 3600;

    fn points(resets_at: i64, values: &[(i64, f64)]) -> Vec<HistoryPoint> {
        let point = |&(minutes, used_percent)| HistoryPoint {
            observed_at: T + minutes * 60,
            used_percent,
            resets_at: Some(resets_at),
        };
        values.iter().map(point).collect()
    }

    #[test]
    fn predicts_exhaustion_before_the_reset() {
        let points = points(T + 4 * HOUR, &[(0, 40.0), (30, 55.0), (60, 70.0)]);
        let forecast = forecast(&points, T + HOUR).unwrap();
        assert_eq!(forecast.exhausts_at, Some(T + 2 * HOUR));
        assert_eq!(forecast.percent_at_reset, 100.0);
    }

    #[test]
    fn slow_or_idle_usage_lasts_until_the_reset() {
        let slow = points(T + 3 * HOUR, &[(0, 10.0), (30, 15.0), (60, 20.0)]);
        let slow = forecast(&slow, T + HOUR).unwrap();
        assert_eq!((slow.exhausts_at, slow.percent_at_reset), (None, 40.0));

        let idle = points(T + 3 * HOUR, &[(0, 10.0), (30, 10.0), (60, 10.0)]);
        assert_eq!(forecast(&idle, T + HOUR).unwrap().percent_at_reset, 10.0);
    }

    #[test]
    fn only_recent_points_of_the_same_period_count() {
        // 리셋 전의 98%와 오래전의 급증은 지금 속도와 관계없다.
        let mut mixed = points(T + 10 * 60, &[(0, 98.0)]);
        mixed.extend(points(
            T + 6 * HOUR,
            &[(20, 0.0), (30, 30.0), (150, 30.0), (180, 30.0), (210, 30.0)],
        ));
        let forecast = forecast(&mixed, T + 210 * 60).unwrap();
        assert_eq!(
            (forecast.exhausts_at, forecast.percent_at_reset),
            (None, 30.0)
        );
    }

    #[test]
    fn says_nothing_without_evidence_or_when_already_spent() {
        let reset = T + 5 * HOUR;
        let cases = [
            (
                points(reset, &[(0, 90.0), (30, 99.0), (60, 100.0)]),
                T + HOUR,
            ),
            (points(reset, &[]), T),
            (points(reset, &[(0, 1.0), (60, 2.0)]), T + HOUR),
            (
                points(reset, &[(0, 1.0), (10, 2.0), (20, 3.0)]),
                T + 20 * 60,
            ),
            (
                points(reset, &[(0, 1.0), (30, 2.0), (60, 3.0)]),
                T + 2 * HOUR,
            ),
            (
                points(T + HOUR, &[(0, 1.0), (30, 2.0), (55, 3.0)]),
                T + HOUR,
            ),
        ];
        for (index, (points, now)) in cases.iter().enumerate() {
            assert_eq!(forecast(points, *now), None, "{index}");
        }
    }
}
