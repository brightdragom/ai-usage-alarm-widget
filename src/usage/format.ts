import type { Reason, UsageSnapshot, UsageWindow } from "./contract";

/** 설치된 CLI로 조회하는 도구. */
const TOOL_NAMES: Record<string, string> = {
  "claude-code": "Claude Code",
  codex: "Codex",
  antigravity: "Antigravity",
};
/** 사용자가 키를 등록해야 조회하는 API 종량제. */
const API_NAMES: Record<string, string> = {
  "openai-api": "OpenAI API",
  "claude-api": "Claude API",
};

export const TOOL_IDS = Object.keys(TOOL_NAMES);
export const API_IDS = Object.keys(API_NAMES);

const REASON_TEXT: Record<Reason, string> = {
  no_data_yet: "도구를 한 번 사용하면 표시됩니다",
  not_installed: "설치되어 있지 않습니다",
  not_signed_in: "로그인이 필요합니다",
  cli_outdated: "도구를 업데이트해야 합니다",
  plan_unsupported: "이 로그인 방식은 사용량을 제공하지 않습니다",
  permission_denied: "실행 권한이 없습니다",
  source_idle: "오래된 측정값입니다",
  window_reset: "리셋됨, 다음 측정 때 갱신",
  poll_failed: "조회하지 못했습니다",
  parse_failed: "출력 형식을 해석하지 못했습니다",
  rate_limited: "조회 제한에 걸려 잠시 기다립니다",
};

/** 터미널에서 실행하면 로그인할 수 있는 명령. */
const SIGN_IN_COMMAND: Record<string, string> = {
  "claude-code": "claude auth login",
  codex: "codex login",
  antigravity: "agy",
};

const API_REASON_TEXT: Partial<Record<Reason, string>> = {
  no_data_yet: "이번 달 비용이 아직 집계되지 않았습니다",
  not_signed_in: "키가 없거나 비용을 볼 권한이 없습니다",
};

export const providerName = (id: string) => TOOL_NAMES[id] ?? API_NAMES[id] ?? id;

export const reasonText = (provider: string, reason: Reason) =>
  (provider in API_NAMES ? API_REASON_TEXT[reason] : undefined) ?? REASON_TEXT[reason];

/** 사용자가 직접 할 수 있는 다음 행동. 할 일이 없으면 null. */
export function nextStep(provider: string, reason: Reason): string | null {
  if (provider in API_NAMES) return reason === "not_signed_in" ? "설정에서 Admin 키를 다시 등록하세요" : null;
  const command = SIGN_IN_COMMAND[provider];
  if (reason === "not_signed_in" && command) return `터미널에서 ${command} 실행`;
  if (reason === "not_installed") return "설치했다면 실행 파일 경로를 입력하세요";
  return null;
}

export function windowLabel({ id, group, windowMinutes }: UsageWindow): string {
  if (id.endsWith("spend_limit")) return "지출 한도";
  if (id === "monthly_budget") return "월 예산";
  if (windowMinutes === null) return group ?? id;
  const hours = windowMinutes / 60;
  const period = hours >= 24 ? `${Math.round(hours / 24)}일` : `${Math.round(hours)}시간`;
  return group === null ? period : `${group} ${period}`;
}

/** 모르는 값은 0%와 구분되도록 대시로 표시한다. */
export const usedText = (percent: number | null) => (percent === null ? "—" : `사용 ${Math.round(percent)}%`);

const MINUTE = 60;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** 올림해서 남은 시간이 0분으로 보이지 않게 한다. */
export function durationText(seconds: number): string {
  const total = Math.ceil(Math.max(0, seconds) / MINUTE) * MINUTE;
  const days = Math.floor(total / DAY);
  const hours = Math.floor((total % DAY) / HOUR);
  const minutes = Math.floor((total % HOUR) / MINUTE);
  if (days > 0) return hours > 0 ? `${days}일 ${hours}시간` : `${days}일`;
  if (hours > 0) return minutes > 0 ? `${hours}시간 ${minutes}분` : `${hours}시간`;
  return `${minutes}분`;
}

export function ageText(seconds: number): string {
  if (seconds < MINUTE) return "방금 측정";
  if (seconds < HOUR) return `${Math.floor(seconds / MINUTE)}분 전 측정`;
  if (seconds < DAY) return `${Math.floor(seconds / HOUR)}시간 전 측정`;
  return `${Math.floor(seconds / DAY)}일 전 측정`;
}

const clock = new Intl.DateTimeFormat("ko-KR", { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
const weekday = new Intl.DateTimeFormat("ko-KR", { weekday: "short" });

const monthDay = new Intl.DateTimeFormat("ko-KR", { month: "long", day: "numeric" });

/** 24시간 안이면 시각만, 한 주 안이면 요일을, 더 멀면 날짜를 붙인다. */
export function timeText(at: number, now: number): string {
  const date = new Date(at * 1000);
  const time = clock.format(date);
  const distance = Math.abs(at - now);
  if (distance < DAY) return time;
  return `${(distance < 7 * DAY ? weekday : monthDay).format(date)} ${time}`;
}

const PERIOD_TEXT = { daily: "오늘", weekly: "이번 주", monthly: "이번 달" };

export function creditsText({ source, credits }: Pick<UsageSnapshot, "source" | "credits">): string {
  if (credits === null) return "";
  const spending = source === "admin-api" ? "지출" : "추가 사용";
  const amount = (value: string) => (credits.unit === "usd" ? `$${value}` : value);
  const parts: string[] = [];
  if (credits.used !== null) {
    const period = credits.period === null ? "" : `${PERIOD_TEXT[credits.period]} `;
    const limit = credits.limit === null ? "" : ` / ${amount(credits.limit)}`;
    parts.push(`${period}${spending} ${amount(credits.used)}${limit}`);
  }
  if (credits.unlimited) parts.push("크레딧 무제한");
  else if (credits.balance !== null) parts.push(`크레딧 잔액 ${amount(credits.balance)}`);
  if (parts.length > 0 && credits.estimated) parts.push("추정치");
  return parts.join(" · ");
}
