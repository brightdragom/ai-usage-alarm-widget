import { type HistoryPoint, type HistorySeries, POLL_MINUTES, type UsageWindow } from "../usage/contract";

const DAY = 24 * 60 * 60;
/** 이보다 길게 비면 선을 끊는다. 가장 긴 조회 간격에, `freshness.rs`가 다음 조회를 기다려 주는 5분을 더했다. */
const MAX_GAP = (Math.max(...POLL_MINUTES) + 5) * 60;
const SAME_PERIOD = 60;

export interface Trend {
  start: number;
  end: number;
  /** 이어서 그릴 수 있는 측정값 묶음. 리셋과 긴 공백에서 나뉜다. */
  segments: HistoryPoint[][];
  resets: number[];
  /** 마지막 측정에서 예측 끝점까지. */
  forecast: { from: HistoryPoint; at: number; percent: number; exhausts: boolean } | null;
}

const MONTH = 31 * DAY;

/** 하루 안에 리셋되는 한도는 24시간, 월 예산은 한 달, 나머지는 7일을 보여준다. */
export function trendSpan({ id, windowMinutes }: UsageWindow): number {
  if (id === "monthly_budget") return MONTH;
  return windowMinutes !== null && windowMinutes * 60 < DAY ? DAY : 7 * DAY;
}

const samePeriod = (a: HistoryPoint, b: HistoryPoint) =>
  a.resetsAt === b.resetsAt ||
  (a.resetsAt !== null && b.resetsAt !== null && Math.abs(a.resetsAt - b.resetsAt) <= SAME_PERIOD);

/**
 * 사용량이 실제로 비워졌는지. 리셋 시각만 뒤로 밀리고 사용률은 그대로인 도구가 있어 시각만 보고 판단하지 않는다.
 * 예고된 시각보다 이르면 크게 줄었을 때만 리셋으로 본다. `alerts.rs`의 `reset`과 같은 원칙이다.
 */
function wasReset(before: HistoryPoint, after: HistoryPoint): boolean {
  if (samePeriod(before, after)) return false;
  const due = before.resetsAt !== null && before.resetsAt <= after.observedAt + SAME_PERIOD;
  return after.usedPercent < (due ? before.usedPercent : before.usedPercent / 2);
}

export function buildTrend({ points, forecast }: HistorySeries, span: number, now: number): Trend {
  // 이력은 폭에 맞춰 솎아서 오므로 간격이 span에 비례해 넓어진다.
  // 비용 API의 집계는 하루까지 늦을 수 있어 그동안은 이어서 그린다.
  const maxGap = span === MONTH ? DAY : Math.max(MAX_GAP, span / 60);
  const segments: HistoryPoint[][] = [];
  const resets: number[] = [];
  let previous: HistoryPoint | undefined;
  for (const point of points) {
    const segment = segments.at(-1);
    const reset = previous !== undefined && wasReset(previous, point);
    if (previous && segment && !reset && point.observedAt - previous.observedAt <= maxGap) {
      segment.push(point);
    } else {
      segments.push([point]);
    }
    if (previous && reset) {
      // 예고된 시각보다 일찍 리셋되는 경우도 있다. 두 측정 사이를 벗어나지 않게 한다.
      resets.push(Math.min(previous.resetsAt ?? point.observedAt, point.observedAt));
    }
    previous = point;
  }

  const at = forecast?.exhaustsAt ?? previous?.resetsAt;
  const line =
    forecast && previous && at
      ? {
          from: previous,
          at,
          percent: forecast.exhaustsAt === null ? forecast.percentAtReset : 100,
          exhausts: forecast.exhaustsAt !== null,
        }
      : null;
  return { start: now - span, end: Math.max(now, line?.at ?? now), segments, resets, forecast: line };
}

export function nearestPoint(trend: Trend, at: number): HistoryPoint | undefined {
  const distance = (point: HistoryPoint) => Math.abs(point.observedAt - at);
  return trend.segments.flat().reduce<HistoryPoint | undefined>(
    (best, point) => (best === undefined || distance(point) < distance(best) ? point : best),
    undefined,
  );
}
