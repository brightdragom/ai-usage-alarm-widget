// contracts/usage-snapshot.schema.json에 대응하는 타입.
// 모르는 값은 0이 아니라 null이고, 시각은 모두 유닉스 초(UTC)다.
// 창 이력, 설정, 최근 알림은 contracts/examples/의 history.json, settings.json, recent-alerts.json과 같은 형식이다.
// 필드나 값이 스키마나 예시와 어긋나면 contract.test.ts가 실패한다.

export const SOURCES = ["statusline", "cli", "admin-api"] as const;
export const STATUSES = ["ok", "stale", "unavailable", "error"] as const;
export const REASONS = [
  "no_data_yet",
  "not_installed",
  "not_signed_in",
  "cli_outdated",
  "plan_unsupported",
  "permission_denied",
  "source_idle",
  "window_reset",
  "poll_failed",
  "parse_failed",
  "rate_limited",
] as const;
export const UNITS = ["usd", "credit"] as const;
export const PERIODS = ["daily", "weekly", "monthly"] as const;

export type Source = (typeof SOURCES)[number];
export type Status = (typeof STATUSES)[number];
export type Reason = (typeof REASONS)[number];
export type Unit = (typeof UNITS)[number];
export type Period = (typeof PERIODS)[number];

export interface UsageWindow {
  id: string;
  group: string | null;
  windowMinutes: number | null;
  usedPercent: number | null;
  resetsAt: number | null;
  disabled: boolean;
}

export interface Credits {
  unit: Unit;
  used: string | null;
  limit: string | null;
  balance: string | null;
  unlimited: boolean;
  estimated: boolean;
  period: Period | null;
}

export interface UsageSnapshot {
  schemaVersion: 1;
  provider: string;
  plan: string | null;
  source: Source;
  status: Status;
  reason: Reason | null;
  observedAt: number | null;
  windows: UsageWindow[];
  credits: Credits | null;
}

export interface HistoryPoint {
  observedAt: number;
  usedPercent: number;
  /** 이 값이 달라지는 지점이 리셋이다. */
  resetsAt: number | null;
}

export interface Forecast {
  /** 리셋 전에 100%에 이르는 시각. 이르지 않으면 null. */
  exhaustsAt: number | null;
  percentAtReset: number;
}

export interface HistorySeries {
  windowId: string;
  points: HistoryPoint[];
  forecast: Forecast | null;
}

export const SIZES = ["small", "medium", "large"] as const;
export const LAYOUTS = ["vertical", "horizontal"] as const;
export const THEMES = ["system", "light", "dark"] as const;
/** 초기화를 알릴 한도: 없음, 다 쓴 것만, 80% 넘게 쓴 것도, 모두. */
export const RESET_ALERTS = ["off", "used_up", "high", "all"] as const;
/** 설정에서 고를 수 있는 조회 간격(분). */
export const POLL_MINUTES = [1, 2, 5, 10, 30] as const;
export const PHONE_APPS = ["telegram", "ntfy"] as const;

export type Size = (typeof SIZES)[number];
export type Layout = (typeof LAYOUTS)[number];
export type Theme = (typeof THEMES)[number];
export type ResetAlerts = (typeof RESET_ALERTS)[number];
export type PhoneApp = (typeof PHONE_APPS)[number];

export interface Settings {
  size: Size;
  /** 도구를 쌓는 방향. */
  layout: Layout;
  theme: Theme;
  alwaysOnTop: boolean;
  visible: boolean;
  /** 앱이 관리한다. 화면은 `Source.autostart()`를 쓴다. */
  autostart: boolean;
  pollIntervalSecs: number;
  alertPercents: number[];
  resetAlerts: ResetAlerts;
  /** 많이 남은 7일 한도가 초기화되기 하루 전에 알린다. */
  earlyResetAlerts: boolean;
  /** 이 속도면 초기화되기 전에 다 쓸 것 같을 때 알린다. */
  runOutAlerts: boolean;
  /** 로그인이 풀리거나 조회가 계속 실패하면 알린다. */
  stoppedAlerts: boolean;
  /** 초기화를 휴대폰으로도 알린다. 외부 서버를 거친다. */
  phoneAlerts: boolean;
  /** 휴대폰에서 알림을 받을 앱. */
  phoneApp: PhoneApp;
  /** ntfy에서 구독할 채널. 셸이 만들고 관리한다. */
  phoneTopic: string | null;
  /** 연결한 텔레그램 봇의 아이디. 셸이 관리한다. */
  telegramBot: string | null;
  hiddenProviders: string[];
  /** 사용자가 정한 도구의 순서. 여기에 없는 도구는 그 뒤에 기본 순서로 놓는다. */
  providerOrder: string[];
  /** 위젯에서 그래프를 접어 둔 도구. */
  collapsedTrends: string[];
  programs: Record<string, string>;
  /** 키를 등록한 API와 월 예산(달러). 예산을 정하지 않았으면 null. */
  apiBudgets: Record<string, number | null>;
  /** 셸이 관리한다. 화면에서는 읽거나 바꾸지 않는다. */
  position: { monitor: string | null; x: number; y: number; size: { width: number; height: number } | null } | null;
}

export const PHONE_STATUSES = ["sending", "sent", "failed", "scheduled", "too_old"] as const;
export type PhoneStatus = (typeof PHONE_STATUSES)[number];

/** 이미 보낸 알림. 문구는 화면에 뜬 것과 같다. */
export interface SentAlert {
  at: number;
  title: string;
  body: string;
  /** 초기화 알림이면 초기화될 예정이던 시각. */
  resetAt: number | null;
  /** 휴대폰으로 보낼 알림이 아니면 null. */
  phone: PhoneStatus | null;
}

/** 도구를 연결하는 단계. */
export type ConnectStep = "checking" | "installing" | "signing_in";

export type Connection = "connected" | "replaces_command" | "not_connected";
