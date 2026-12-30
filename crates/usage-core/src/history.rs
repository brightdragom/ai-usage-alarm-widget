//! 사용률 이력. 추이 그래프와 소진 예측에 쓴다.

use std::fs;
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, params};
use serde::{Deserialize, Serialize};

use crate::forecast::{Forecast, forecast};
use crate::snapshot::{Status, UsageSnapshot};

const KEEP_SECS: i64 = 90 * 24 * 3600;
/// 위젯 그래프의 너비보다 촘촘한 점은 보이지 않는다.
const MAX_POINTS: i64 = 240;

/// 한도 하나의 시계열. `contracts/examples/history.json`과 형식이 같아야 한다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistorySeries {
    pub window_id: String,
    pub points: Vec<HistoryPoint>,
    /// 근거가 부족하면 `None`.
    pub forecast: Option<Forecast>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryPoint {
    pub observed_at: i64,
    pub used_percent: f64,
    /// 값이 달라지는 지점이 리셋이다.
    pub resets_at: Option<i64>,
}

pub struct History {
    db: Connection,
}

impl History {
    /// 데이터 폴더의 이력을 연다. 파일이 깨졌으면 옆에 남겨 두고 새로 시작한다.
    pub fn open_in(data_dir: &Path) -> rusqlite::Result<Self> {
        let path = data_dir.join("history.db");
        // 폴더를 만들지 못하면 바로 아래에서 여는 데 실패한다.
        let _ = fs::create_dir_all(data_dir);
        match Self::open(&path) {
            Err(error) if is_corrupt(&error) => {
                let _ = fs::rename(&path, path.with_extension("broken.db"));
                Self::open(&path)
            }
            opened => opened,
        }
    }

    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::prepare(Connection::open(path)?)
    }

    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(db: Connection) -> rusqlite::Result<Self> {
        db.busy_timeout(Duration::from_secs(5))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS samples (
                 provider     TEXT    NOT NULL,
                 window_id    TEXT    NOT NULL,
                 observed_at  INTEGER NOT NULL,
                 used_percent REAL    NOT NULL,
                 resets_at    INTEGER,
                 PRIMARY KEY (provider, window_id, observed_at)
             ) WITHOUT ROWID;",
        )?;
        Ok(Self { db })
    }

    /// 새로 측정한 값만 남긴다. 같은 측정을 다시 넣어도 늘어나지 않는다.
    pub fn record(&mut self, snapshot: &UsageSnapshot) -> rusqlite::Result<()> {
        let (Status::Ok, Some(observed_at)) = (snapshot.status, snapshot.observed_at) else {
            return Ok(());
        };
        let tx = self.db.transaction()?;
        for window in snapshot.windows.iter().filter(|window| !window.disabled) {
            if let Some(used_percent) = window.used_percent {
                tx.execute(
                    "INSERT OR IGNORE INTO samples VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        snapshot.provider,
                        window.id,
                        observed_at,
                        used_percent,
                        window.resets_at
                    ],
                )?;
            }
        }
        tx.execute(
            "DELETE FROM samples WHERE observed_at < ?1",
            [observed_at - KEEP_SECS],
        )?;
        tx.commit()
    }

    /// 예산이나 계정이 바뀌면 전에 계산한 비율과 이을 수 없다.
    pub fn forget(&mut self, provider: &str) -> rusqlite::Result<()> {
        self.db
            .execute("DELETE FROM samples WHERE provider = ?1", [provider])?;
        Ok(())
    }

    /// `since`부터 `until`까지의 시계열. 점이 많으면 구간마다 마지막 측정만 고른다.
    pub fn series(
        &self,
        provider: &str,
        since: i64,
        until: i64,
    ) -> rusqlite::Result<Vec<HistorySeries>> {
        let bucket = ((until - since) / MAX_POINTS).max(1);
        // MAX()와 함께 고른 열은 그 최댓값이 있는 행에서 온다 (SQLite의 문서화된 동작).
        // 리셋 전후의 점이 한 구간에 섞이지 않도록 resets_at도 묶음에 넣는다.
        let mut query = self.db.prepare_cached(
            "SELECT window_id, MAX(observed_at), used_percent, resets_at
             FROM samples
             WHERE provider = ?1 AND observed_at BETWEEN ?2 AND ?3
             GROUP BY window_id, resets_at, (observed_at - ?2) / ?4
             ORDER BY window_id, 2",
        )?;
        let rows = query.query_map(params![provider, since, until, bucket], |row| {
            Ok((
                row.get::<_, String>(0)?,
                HistoryPoint {
                    observed_at: row.get(1)?,
                    used_percent: row.get(2)?,
                    resets_at: row.get(3)?,
                },
            ))
        })?;

        let mut series: Vec<HistorySeries> = Vec::new();
        for row in rows {
            let (window_id, point) = row?;
            match series.last_mut() {
                Some(last) if last.window_id == window_id => last.points.push(point),
                _ => series.push(HistorySeries {
                    window_id,
                    points: vec![point],
                    forecast: None,
                }),
            }
        }
        for one in &mut series {
            one.forecast = forecast(&one.points, until);
        }
        Ok(series)
    }
}

fn is_corrupt(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;
    use crate::schedule::DEFAULT_INTERVAL_SECS;
    use crate::snapshot::{Reason, Source, UsageWindow};

    const T: i64 = 1_738_420_000;

    fn sample(observed_at: i64, used_percent: Option<f64>, resets_at: i64) -> UsageSnapshot {
        let window = UsageWindow {
            id: "five_hour".into(),
            group: None,
            window_minutes: Some(300),
            used_percent,
            resets_at: Some(resets_at),
            disabled: false,
        };
        UsageSnapshot::measured(Provider::ClaudeCode, Source::Cli, observed_at, vec![window])
    }

    fn points(history: &History, since: i64, until: i64) -> Vec<(i64, f64)> {
        let series = history.series("claude-code", since, until).unwrap();
        series
            .into_iter()
            .flat_map(|s| s.points)
            .map(|p| (p.observed_at, p.used_percent))
            .collect()
    }

    #[test]
    fn keeps_each_measurement_once_and_skips_unknown_values() {
        let mut history = History::in_memory().unwrap();
        for snapshot in [
            sample(T, Some(10.0), T + 9000),
            sample(T, Some(10.0), T + 9000),
            sample(T + 300, None, T + 9000),
            sample(T + 600, Some(12.0), T + 9000).at(T + 90_000, DEFAULT_INTERVAL_SECS),
            UsageSnapshot::failed(Provider::ClaudeCode, Source::Cli, Reason::PollFailed),
        ] {
            history.record(&snapshot).unwrap();
        }
        assert_eq!(points(&history, 0, T + 1000), [(T, 10.0)]);
    }

    #[test]
    fn long_ranges_are_thinned_without_losing_the_reset() {
        let mut history = History::in_memory().unwrap();
        let reset = T + 3 * 24 * 3600 + 30;
        for i in 0..2016 {
            let at = T + i * 300;
            let resets_at = if at < reset { reset } else { reset + 7 * 86400 };
            let used = if at < reset { 80.0 } else { 1.0 };
            history.record(&sample(at, Some(used), resets_at)).unwrap();
        }
        let found = points(&history, T, T + 7 * 86400);
        assert!(found.len() <= 242, "{}", found.len());
        let before = found.iter().rfind(|(_, used)| *used == 80.0).unwrap().0;
        let after = found.iter().find(|(_, used)| *used == 1.0).unwrap().0;
        assert!(before < reset && after >= reset && after - before <= 3000);
    }

    #[test]
    fn old_samples_are_removed_and_data_survives_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        let mut history = History::open(&path).unwrap();
        history.record(&sample(T, Some(1.0), T + 60)).unwrap();
        let later = T + KEEP_SECS + 1;
        history
            .record(&sample(later, Some(2.0), later + 60))
            .unwrap();
        drop(history);
        assert_eq!(
            points(&History::open(&path).unwrap(), 0, later),
            [(later, 2.0)]
        );
    }

    #[test]
    fn broken_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("history.db"),
            "not a database, just text ".repeat(100),
        )
        .unwrap();
        let mut history = History::open_in(dir.path()).unwrap();
        history.record(&sample(T, Some(1.0), T + 60)).unwrap();
        assert!(dir.path().join("history.broken.db").exists());
        assert_eq!(points(&history, T, T), [(T, 1.0)]);
    }
}
