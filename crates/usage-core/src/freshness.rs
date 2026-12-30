//! 측정한 지 오래됐거나 리셋이 지난 값을 표시한다.

use crate::provider::spend::month;
use crate::snapshot::{Reason, Source, Status, UsageSnapshot};

/// 이 시간이 지나면 오래된 값으로 본다. 기본 폴링 간격(5분)의 3배다.
const STALE_AFTER_SECS: i64 = 15 * 60;
/// 조회 간격을 길게 골랐으면 다음 조회가 이만큼 늦을 때까지 기다린다. 조회 한 번은 몇 분 안에 끝나거나 실패한다.
const POLL_GRACE_SECS: i64 = 5 * 60;
/// 비용 API는 하루까지 늦게 집계된다고 문서에 적혀 있다.
const API_STALE_AFTER_SECS: i64 = 26 * 60 * 60;

impl UsageSnapshot {
    /// `now` 시점에 보여줄 상태로 바꾼다. 실패한 스냅샷은 지난 기간의 값만 지우고 상태는 그대로 둔다.
    /// `poll_interval_secs`는 사용자가 고른 조회 간격이다. 다음 조회가 올 때가 되지 않은 값은 오래된 값이 아니다.
    #[must_use]
    pub fn at(mut self, now: i64, poll_interval_secs: i64) -> Self {
        let Some(observed_at) = self.observed_at else {
            return self;
        };

        let mut reset = false;
        for window in &mut self.windows {
            if window.resets_at.is_some_and(|resets_at| resets_at <= now) {
                // 지난 기간의 사용률이다. 새 기간의 값은 모르므로 0으로 추측하지 않는다.
                window.used_percent = None;
                window.resets_at = None;
                reset = true;
            }
        }

        if self.source == Source::AdminApi && month(observed_at) != month(now) {
            // 지난달 지출이다. 그대로 두면 "이번 달 지출"로 보인다.
            self.credits = None;
            reset = true;
        }

        if self.status != Status::Ok {
            return self;
        }
        let reason = if reset {
            Reason::WindowReset
        } else if now - observed_at > stale_after(self.source, poll_interval_secs) {
            Reason::SourceIdle
        } else {
            return self;
        };
        self.status = Status::Stale;
        self.reason = Some(reason);
        self
    }
}

fn stale_after(source: Source, poll_interval_secs: i64) -> i64 {
    match source {
        Source::Statusline => STALE_AFTER_SECS,
        Source::Cli => STALE_AFTER_SECS.max(poll_interval_secs + POLL_GRACE_SECS),
        Source::AdminApi => API_STALE_AFTER_SECS,
    }
}
