import recentAlerts from "../../contracts/examples/recent-alerts.json";
import type { HistoryPoint, HistorySeries, SentAlert, Settings, UsageSnapshot } from "../usage/contract";
import type { Source } from "../usage/source";

interface Fixture {
  now: number;
  expected: UsageSnapshot;
}

const fixtures = import.meta.glob<Fixture>("../../fixtures/*/*.json", { eager: true, import: "default" });
const examples = import.meta.glob<UsageSnapshot>("../../contracts/examples/valid/*.json", { eager: true, import: "default" });

const unixNow = () => Math.floor(Date.now() / 1000);

/** 픽스처의 시각은 고정되어 있으므로 지금 시점으로 옮긴다. */
function shift(snapshot: UsageSnapshot, from: number): UsageSnapshot {
  const offset = unixNow() - from;
  const move = (at: number | null) => (at === null ? null : at + offset);
  return {
    ...snapshot,
    observedAt: move(snapshot.observedAt),
    windows: snapshot.windows.map((window) => ({ ...window, resetsAt: move(window.resetsAt) })),
  };
}

/** 이름과 함께 모든 픽스처와 계약 예시. */
export const devCases: [string, UsageSnapshot][] = [
  ...Object.entries(fixtures).map(([path, { now, expected }]): [string, UsageSnapshot] => [path, shift(expected, now)]),
  ...Object.entries(examples).map(([path, snapshot]): [string, UsageSnapshot] => [path, shift(snapshot, snapshot.observedAt ?? 0)]),
].map(([path, snapshot]) => [path.replace(/^.*\/([^/]+\/[^/]+)\.json$/, "$1"), snapshot]);

export const devSettings: Settings = {
  size: "medium",
  layout: "vertical",
  theme: "system",
  alwaysOnTop: true,
  visible: true,
  autostart: false,
  pollIntervalSecs: 300,
  alertPercents: [80, 95],
  resetAlerts: "high",
  earlyResetAlerts: true,
  runOutAlerts: true,
  stoppedAlerts: true,
  phoneAlerts: false,
  phoneApp: "telegram",
  phoneTopic: null,
  telegramBot: null,
  hiddenProviders: [],
  providerOrder: [],
  collapsedTrends: [],
  programs: {},
  apiBudgets: {},
  position: null,
};

/** 현재 값에서 거꾸로 만든 가짜 이력. 리셋, 측정 공백, 예측을 모두 담는다. */
function fakeHistory(snapshot: UsageSnapshot, span: number): HistorySeries[] {
  const now = unixNow();
  return snapshot.windows.flatMap(({ id, usedPercent, resetsAt, windowMinutes }) => {
    if (usedPercent === null) return [];
    const period = (windowMinutes ?? 43_200) * 60;
    const reset = resetsAt ?? now + period / 2;
    const step = span / 240;
    const points: HistoryPoint[] = [];
    for (let at = now - span; at <= now; at += step) {
      const periodsAgo = Math.ceil((reset - at) / period) - 1;
      const elapsed = 1 - (reset - periodsAgo * period - at) / period;
      const peak = periodsAgo === 0 ? usedPercent / (1 - (reset - now) / period) : 55 + ((periodsAgo * 37) % 45);
      const hour = ((at / 3600) % 24) + 9;
      const gap = span <= 86_400 && hour > 15 && hour < 18;
      if (!gap) points.push({ observedAt: Math.round(at), usedPercent: Math.round(peak * elapsed), resetsAt: reset - periodsAgo * period });
    }
    const last = points.at(-1);
    const rate = usedPercent / Math.max(1, period - (reset - now));
    const atReset = usedPercent + rate * (reset - now);
    const exhaustsAt = atReset >= 100 && usedPercent < 100 ? Math.round(now + (100 - usedPercent) / rate) : null;
    return [{ windowId: id, points, forecast: last && resetsAt !== null && usedPercent < 100 ? { exhaustsAt, percentAtReset: Math.min(100, atReset) } : null }];
  });
}

const nothing = () => () => undefined;

export function devSource(snapshots: UsageSnapshot[], settings: Settings = devSettings): Source {
  return {
    snapshots: async () => snapshots,
    history: async (provider, span) => snapshots.filter((s) => s.provider === provider).flatMap((s) => fakeHistory(s, span)),
    refresh: async () => undefined,
    recentAlerts: async () => recentAlerts as SentAlert[],
    log: async () =>
      "2025-02-01 21:20:00 알림 claude-code/five_hour Over(80), 사용 81%, 리셋 2025-02-01 22:30:00, 휴대폰 해당 없음\n2025-02-01 22:36:00 codex/primary: 사용 84% → 2%, 리셋 2025-02-01 22:30:00 → 2025-02-02 03:30:00, 초기화\n",
    settings: async () => settings,
    updateSettings: async (next) => next,
    setApiKey: async (provider) => ({ ...settings, apiBudgets: { ...settings.apiBudgets, [provider]: null } }),
    deleteApiKey: async (provider) => ({
      ...settings,
      apiBudgets: Object.fromEntries(Object.entries(settings.apiBudgets).filter(([id]) => id !== provider)),
    }),
    connectTool: async () => undefined,
    cancelConnectTool: async () => undefined,
    connecting: async () => ({}),
    autostart: async () => false,
    setAutostart: async (enabled) => enabled,
    connection: async () => "replaces_command",
    setConnected: async (connected) => (connected ? "connected" : "replaces_command"),
    testPhoneAlert: async () => undefined,
    connectTelegram: async () => "my_usage_bot",
    disconnectTelegram: async () => ({ ...settings, telegramBot: null }),
    openTelegram: async () => undefined,
    openSettings: async () => undefined,
    version: async () => "0.5.0",
    fitWidget: async () => undefined,
    onUsageChanged: nothing,
    onSettingsChanged: nothing,
    onPeekChanged: nothing,
  };
}
