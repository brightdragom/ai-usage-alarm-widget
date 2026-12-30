//! `contracts/usage-snapshot.schema.json`에 대응하는 타입.
//! 모르는 값은 0이 아니라 `None`이고, 시각은 모두 유닉스 초(UTC)다.

use serde::{Deserialize, Serialize};

use crate::provider::Provider;

/// 도구 하나의 사용량을 한 번 측정한 결과.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UsageSnapshot {
    pub schema_version: SchemaVersion,
    pub provider: String,
    pub plan: Option<String>,
    pub source: Source,
    pub status: Status,
    /// `status`가 `Ok`일 때만 `None`이다.
    pub reason: Option<Reason>,
    /// 도구가 이 값을 내놓은 시각. 우리가 읽은 시각이 아니다.
    pub observed_at: Option<i64>,
    pub windows: Vec<UsageWindow>,
    pub credits: Option<Credits>,
}

impl UsageSnapshot {
    /// 도구에서 값을 받은 결과.
    pub(crate) fn measured(
        provider: Provider,
        source: Source,
        observed_at: i64,
        windows: Vec<UsageWindow>,
    ) -> Self {
        Self {
            schema_version: SchemaVersion,
            provider: provider.id().to_owned(),
            plan: None,
            source,
            status: Status::Ok,
            reason: None,
            observed_at: Some(observed_at),
            windows,
            credits: None,
        }
    }

    /// 값을 얻지 못한 결과. `status`는 이유에 따라 정해진다.
    pub(crate) fn failed(provider: Provider, source: Source, reason: Reason) -> Self {
        Self {
            schema_version: SchemaVersion,
            provider: provider.id().to_owned(),
            plan: None,
            source,
            status: reason.status(),
            reason: Some(reason),
            observed_at: None,
            windows: Vec::new(),
            credits: None,
        }
    }

    pub(crate) fn with_plan(mut self, plan: Option<String>) -> Self {
        self.plan = plan;
        self
    }

    pub(crate) fn with_credits(mut self, credits: Option<Credits>) -> Self {
        self.credits = credits;
        self
    }
}

/// 기간별 한도 하나 (예: 5시간, 7일).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UsageWindow {
    /// 이력을 잇는 키. 표시 이름이 바뀌어도 유지한다.
    pub id: String,
    pub group: Option<String>,
    pub window_minutes: Option<u32>,
    /// 지출 한도는 100을 넘을 수 있다.
    pub used_percent: Option<f64>,
    pub resets_at: Option<i64>,
    pub disabled: bool,
}

/// 금액이나 크레딧. 부동소수점 오차를 피하려고 10진 문자열로 둔다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Credits {
    pub unit: Unit,
    pub used: Option<String>,
    pub limit: Option<String>,
    pub balance: Option<String>,
    pub unlimited: bool,
    /// 청구액이 아닌 추정치면 `true`.
    pub estimated: bool,
    pub period: Option<Period>,
}

/// 계약의 버전. 다른 숫자는 역직렬화에서 거부한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(into = "u8", try_from = "u8")]
pub struct SchemaVersion;

impl SchemaVersion {
    pub const CURRENT: u8 = 1;
}

impl From<SchemaVersion> for u8 {
    fn from(_: SchemaVersion) -> Self {
        SchemaVersion::CURRENT
    }
}

impl TryFrom<u8> for SchemaVersion {
    type Error = String;

    fn try_from(version: u8) -> Result<Self, Self::Error> {
        if version == Self::CURRENT {
            Ok(Self)
        } else {
            Err(format!("지원하지 않는 schemaVersion: {version}"))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    Statusline,
    Cli,
    AdminApi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// 최신 값.
    Ok,
    /// 값은 있으나 오래됐거나 리셋됐다.
    Stale,
    /// 사용자가 조치해야 값이 생긴다.
    Unavailable,
    /// 조회나 해석에 실패했다.
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    NoDataYet,
    NotInstalled,
    NotSignedIn,
    CliOutdated,
    PlanUnsupported,
    PermissionDenied,
    SourceIdle,
    WindowReset,
    PollFailed,
    ParseFailed,
    RateLimited,
}

impl Reason {
    /// 공식 프로그램을 새로 설치하면 해결되는지.
    pub(crate) fn needs_install(self) -> bool {
        matches!(self, Self::NotInstalled | Self::CliOutdated)
    }

    fn status(self) -> Status {
        match self {
            Self::NoDataYet
            | Self::NotInstalled
            | Self::NotSignedIn
            | Self::CliOutdated
            | Self::PlanUnsupported
            | Self::PermissionDenied => Status::Unavailable,
            Self::SourceIdle | Self::WindowReset => Status::Stale,
            Self::PollFailed | Self::ParseFailed | Self::RateLimited => Status::Error,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Usd,
    Credit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    Daily,
    Weekly,
    Monthly,
}
