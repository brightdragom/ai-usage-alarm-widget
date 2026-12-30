import { expect, test } from "vitest";
import historyExample from "../../contracts/examples/history.json";
import recentAlertsExample from "../../contracts/examples/recent-alerts.json";
import settingsExample from "../../contracts/examples/settings.json";
import schema from "../../contracts/usage-snapshot.schema.json";
import {
  type Credits,
  type Forecast,
  type HistoryPoint,
  type HistorySeries,
  LAYOUTS,
  PERIODS,
  PHONE_APPS,
  PHONE_STATUSES,
  REASONS,
  type SentAlert,
  type Settings,
  SIZES,
  SOURCES,
  STATUSES,
  THEMES,
  UNITS,
  type UsageSnapshot,
  type UsageWindow,
} from "./contract";

// Record<keyof T, true>는 TS 타입에 필드를 더하거나 빼면 컴파일이 실패하게 만든다.
const snapshotKeys: Record<keyof UsageSnapshot, true> = {
  schemaVersion: true,
  provider: true,
  plan: true,
  source: true,
  status: true,
  reason: true,
  observedAt: true,
  windows: true,
  credits: true,
};
const windowKeys: Record<keyof UsageWindow, true> = {
  id: true,
  group: true,
  windowMinutes: true,
  usedPercent: true,
  resetsAt: true,
  disabled: true,
};
const creditKeys: Record<keyof Credits, true> = {
  unit: true,
  used: true,
  limit: true,
  balance: true,
  unlimited: true,
  estimated: true,
  period: true,
};
const seriesKeys: Record<keyof HistorySeries, true> = { windowId: true, points: true, forecast: true };
const pointKeys: Record<keyof HistoryPoint, true> = { observedAt: true, usedPercent: true, resetsAt: true };
const forecastKeys: Record<keyof Forecast, true> = { exhaustsAt: true, percentAtReset: true };
const alertKeys: Record<keyof SentAlert, true> = { at: true, title: true, body: true, resetAt: true, phone: true };
const settingsKeys: Record<keyof Settings, true> = {
  size: true,
  layout: true,
  theme: true,
  alwaysOnTop: true,
  visible: true,
  autostart: true,
  pollIntervalSecs: true,
  alertPercents: true,
  resetAlerts: true,
  earlyResetAlerts: true,
  runOutAlerts: true,
  stoppedAlerts: true,
  phoneAlerts: true,
  phoneApp: true,
  phoneTopic: true,
  telegramBot: true,
  hiddenProviders: true,
  providerOrder: true,
  collapsedTrends: true,
  programs: true,
  apiBudgets: true,
  position: true,
};

const { properties } = schema;
const sorted = (values: readonly (string | null)[]) => values.filter((v) => v !== null).toSorted();

test("필드 이름이 스키마와 같다", () => {
  expect(sorted(Object.keys(snapshotKeys))).toEqual(sorted(Object.keys(properties)));
  expect(sorted(Object.keys(windowKeys))).toEqual(sorted(Object.keys(properties.windows.items.properties)));
  expect(sorted(Object.keys(creditKeys))).toEqual(sorted(Object.keys(properties.credits.properties)));
});

test("허용 값이 스키마와 같다", () => {
  expect(sorted(SOURCES)).toEqual(sorted(properties.source.enum));
  expect(sorted(STATUSES)).toEqual(sorted(properties.status.enum));
  expect(sorted(REASONS)).toEqual(sorted(properties.reason.enum));
  expect(sorted(UNITS)).toEqual(sorted(properties.credits.properties.unit.enum));
  expect(sorted(PERIODS)).toEqual(sorted(properties.credits.properties.period.enum));
});

test("이력, 최근 알림, 설정의 필드 이름이 예시와 같다", () => {
  const [series] = historyExample;
  expect(sorted(Object.keys(seriesKeys))).toEqual(sorted(Object.keys(series ?? {})));
  expect(sorted(Object.keys(pointKeys))).toEqual(sorted(Object.keys(series?.points[0] ?? {})));
  expect(sorted(Object.keys(forecastKeys))).toEqual(sorted(Object.keys(series?.forecast ?? {})));
  for (const alert of recentAlertsExample) {
    expect(sorted(Object.keys(alertKeys))).toEqual(sorted(Object.keys(alert)));
    expect([...PHONE_STATUSES, null]).toContain(alert.phone);
  }
  expect(sorted(Object.keys(settingsKeys))).toEqual(sorted(Object.keys(settingsExample)));
  expect(SIZES).toContain(settingsExample.size);
  expect(LAYOUTS).toContain(settingsExample.layout);
  expect(THEMES).toContain(settingsExample.theme);
  expect(PHONE_APPS).toContain(settingsExample.phoneApp);
});
