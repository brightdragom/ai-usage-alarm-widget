import type { UsageSnapshot, UsageWindow } from "./contract";

export type Severity = "normal" | "warning" | "critical";

export const SEVERITY_TEXT: Record<Severity, string | null> = { normal: null, warning: "주의", critical: "위험" };

export function severity(percent: number | null): Severity {
  if (percent === null || percent < 80) return "normal";
  return percent < 95 ? "warning" : "critical";
}

export const activeWindows = (snapshot: UsageSnapshot) => snapshot.windows.filter((window) => !window.disabled);

/** 사용률이 가장 높은 한도. 값이 하나도 없으면 첫 번째 한도. */
export function tightest(windows: UsageWindow[]): UsageWindow | undefined {
  return windows.toSorted((a, b) => (b.usedPercent ?? -1) - (a.usedPercent ?? -1))[0];
}

/** 기간이 가장 짧은 한도. 기간이 같으면 먼저 나온 것. */
export function shortest(windows: UsageWindow[]): UsageWindow | undefined {
  return windows.toSorted((a, b) => (a.windowMinutes ?? Number.MAX_VALUE) - (b.windowMinutes ?? Number.MAX_VALUE))[0];
}
