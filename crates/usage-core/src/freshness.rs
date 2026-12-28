//! 측정한 지 오래됐거나 리셋이 지난 값을 표시한다.

use crate::provider::spend::month;
use crate::snapshot::{Reason, Source, Status, UsageSnapshot};

/// 이 시간이 지나면 오래된 값으로 본다. 기본 폴링 간격(5분)의 3배다.
pub const STALE_AFTER_SECS: i64 = 15 * 60;
/// 비용 API는 하루까지 늦게 집계된다고 문서에 적혀 있다.
const API_STALE_AFTER_SECS: i64 = 26 * 60 * 60;

impl UsageSnapshot {
    /// `now` 시점에 보여줄 상태로 바꾼다. 실패한 스냅샷은 지난 기간의 값만 지우고 상태는 그대로 둔다.
    #[must_use]
    pub fn at(mut self, now: i64) -> Self {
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
        } else if now - observed_at > stale_after(self.source) {
            Reason::SourceIdle
        } else {
            return self;
        };
        self.status = Status::Stale;
        self.reason = Some(reason);
        self
    }
}

fn stale_after(source: Source) -> i64 {
    match source {
        Source::Statusline | Source::Cli => STALE_AFTER_SECS,
        Source::AdminApi => API_STALE_AFTER_SECS,
    }
}
