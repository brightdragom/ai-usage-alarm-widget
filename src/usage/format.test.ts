import { expect, test } from "vitest";
import type { Credits, UsageWindow } from "./contract";
import { ageText, creditsText, durationText, usedText, windowLabel } from "./format";

const usageWindow = (overrides: Partial<UsageWindow>): UsageWindow => ({
  id: "five_hour",
  group: null,
  windowMinutes: 300,
  usedPercent: 0,
  resetsAt: null,
  disabled: false,
  ...overrides,
});

test("모르는 사용률은 0%와 다르게 보인다", () => {
  expect(usedText(null)).toBe("—");
  expect(usedText(0)).toBe("사용 0%");
  expect(usedText(104)).toBe("사용 104%");
});

test("창 이름은 기간으로 정한다", () => {
  expect(windowLabel(usageWindow({}))).toBe("5시간");
  expect(windowLabel(usageWindow({ windowMinutes: 10080 }))).toBe("7일");
  expect(windowLabel(usageWindow({ windowMinutes: 10080, group: "gemini" }))).toBe("gemini 7일");
  expect(windowLabel(usageWindow({ windowMinutes: 10080, group: "Gemini Models" }))).toBe("Gemini 7일");
  expect(windowLabel(usageWindow({ windowMinutes: 10080, group: "Claude and GPT models" }))).toBe("Claude and GPT 7일");
  expect(windowLabel(usageWindow({ id: "spend_limit", windowMinutes: null }))).toBe("지출 한도");
  expect(windowLabel(usageWindow({ id: "codex:spend_limit", windowMinutes: null }))).toBe("지출 한도");
});

test("남은 시간은 큰 단위 두 개까지, 분은 올림한다", () => {
  expect(durationText(4 * 86400 + 3 * 3600 + 59)).toBe("4일 3시간");
  expect(durationText(3 * 3600 + 12 * 60)).toBe("3시간 12분");
  expect(durationText(59 * 60 + 1)).toBe("1시간");
  expect(durationText(1)).toBe("1분");
});

test("측정 시각은 지난 시간으로 보여준다", () => {
  expect([10, 125, 7300, 200_000].map(ageText)).toEqual(["방금 측정", "2분 전 측정", "2시간 전 측정", "2일 전 측정"]);
});

test("크레딧은 있는 값만 보여준다", () => {
  const none: Credits = { unit: "usd", used: null, limit: null, balance: null, unlimited: false, estimated: true, period: null };
  const text = (credits: Partial<Credits>, source: "cli" | "admin-api" = "cli") => creditsText({ source, credits: { ...none, ...credits } });
  expect(creditsText({ source: "cli", credits: null })).toBe("");
  expect(text({})).toBe("");
  expect(text({ used: "3.20", limit: "50", period: "monthly" })).toBe("이번 달 추가 사용 $3.20 / $50 · 추정치");
  expect(text({ unit: "credit", balance: "12.5", estimated: false })).toBe("크레딧 잔액 12.5");
  expect(text({ unlimited: true, estimated: false })).toBe("크레딧 무제한");
  expect(text({ used: "42.17", estimated: false, period: "monthly" }, "admin-api")).toBe("이번 달 지출 $42.17");
});
