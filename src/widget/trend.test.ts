import { expect, test } from "vitest";
import { type HistoryPoint, POLL_MINUTES } from "../usage/contract";
import { buildTrend, nearestPoint, trendSpan } from "./trend";

const NOW = 1_738_420_000;
const HOUR = 3600;
const DAY = 24 * HOUR;
const point = (minutesAgo: number, usedPercent: number, resetsAt: number | null): HistoryPoint => ({
  observedAt: NOW - minutesAgo * 60,
  usedPercent,
  resetsAt,
});
const build = (points: HistoryPoint[], forecast: { exhaustsAt: number | null; percentAtReset: number } | null = null, span = DAY) =>
  buildTrend({ windowId: "w", points, forecast }, span, NOW);
const sizes = (points: HistoryPoint[], span?: number) => build(points, null, span).segments.map((s) => s.length);

test("리셋에서 선을 끊고 리셋 시각에 표시한다", () => {
  const old = NOW - 12 * 60;
  const trend = build([point(20, 90, old), point(15, 95, old), point(10, 1, NOW + HOUR), point(5, 2, NOW + HOUR)]);
  expect(trend.segments.map((s) => s.length)).toEqual([2, 2]);
  expect(trend.resets).toEqual([old]);
});

test("예고보다 일찍 리셋되면 새 값을 본 시각에 표시한다", () => {
  const trend = build([point(10, 90, NOW + HOUR), point(5, 1, NOW + 5 * HOUR)]);
  expect(trend.resets).toEqual([NOW - 5 * 60]);
});

test("리셋 시각이 1초 흔들리는 것은 리셋이 아니다", () => {
  expect(sizes([point(10, 5, NOW + HOUR), point(5, 6, NOW + HOUR + 1), point(0, 6, NOW + HOUR)])).toEqual([3]);
});

test("사용률이 그대로인데 리셋 시각만 밀리면 리셋이 아니다", () => {
  const week = 7 * DAY;
  const moved = build([point(15, 52, NOW + 2 * HOUR), point(10, 53, NOW + 2 * HOUR), point(5, 53, NOW + week), point(0, 54, NOW + week)]);
  expect([moved.segments.length, moved.resets]).toEqual([1, []]);
  // 예고된 시각이 지났는데도 줄지 않은 경우.
  const overdue = build([point(10, 100, NOW - 7 * 60), point(5, 100, NOW + week)]);
  expect([overdue.segments.length, overdue.resets]).toEqual([1, []]);
  // 예고된 시각이 지나고 조금만 준 경우.
  const slightly = build([point(10, 85, NOW - 7 * 60), point(5, 84, NOW + week)]);
  expect([slightly.segments.length, slightly.resets]).toEqual([1, []]);
  // 조회할 때마다 밀리는 경우. 조금 줄어든 것도 리셋은 아니다.
  const sliding = build([10, 5, 0].map((ago) => point(ago, 40 + ago, NOW - ago * 60 + week)));
  expect([sliding.segments.length, sliding.resets]).toEqual([1, []]);
});

test("리셋 시각을 처음 알게 된 것은 리셋이 아니다", () => {
  const trend = build([point(10, 0, null), point(5, 3, NOW + HOUR)]);
  expect([trend.segments.length, trend.resets]).toEqual([1, []]);
});

test("측정이 오래 비면 잇지 않는다", () => {
  const points = [point(120, 5, null), point(115, 6, null), point(30, 8, null)];
  expect(sizes(points)).toEqual([2, 1]);
  expect(sizes(points, 7 * DAY), "넓은 범위에서는 점 간격도 넓다").toEqual([3]);
});

test("고를 수 있는 가장 긴 간격으로 조회해도 선이 이어진다", () => {
  // 조회 한 번이 몇 분 걸리면 측정 사이가 간격보다 조금 더 벌어진다.
  const every = Math.max(...POLL_MINUTES) + 3;
  expect(sizes([3, 2, 1, 0].map((polls) => point(polls * every, 10 - polls, null)))).toEqual([4]);
  expect(sizes([point(every * 2, 5, null), point(0, 6, null)]), "한 번 빠지면 끊는다").toEqual([1, 1]);
});

test("월 예산은 한 달을 보여주고 집계가 하루 늦어도 잇는다", () => {
  const span = trendSpan({ id: "monthly_budget", group: null, windowMinutes: null, usedPercent: 5, resetsAt: null, disabled: false });
  expect(span).toBe(31 * DAY);
  expect(sizes([point(60 * 60, 5, null), point(37 * 60, 6, null), point(0, 8, null)], span)).toEqual([2, 1]);
});

test("예측이 있을 때만 미래까지 넓힌다", () => {
  const points = [point(5, 50, NOW + 2 * HOUR), point(0, 60, NOW + 2 * HOUR)];
  expect(build(points).end).toBe(NOW);
  const exhausting = build(points, { exhaustsAt: NOW + HOUR, percentAtReset: 100 });
  expect(exhausting.end).toBe(NOW + HOUR);
  expect(exhausting.forecast).toMatchObject({ percent: 100, exhausts: true });
  const lasting = build(points, { exhaustsAt: null, percentAtReset: 70 });
  expect(lasting.end).toBe(NOW + 2 * HOUR);
  expect(lasting.forecast).toMatchObject({ percent: 70, exhausts: false });
});

test("가장 가까운 측정을 찾는다", () => {
  const trend = build([point(60, 1, null), point(10, 2, null)]);
  expect(nearestPoint(trend, NOW - 20 * 60)?.usedPercent).toBe(2);
  expect(nearestPoint(build([]), NOW)).toBeUndefined();
});
