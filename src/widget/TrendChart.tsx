import { type PointerEvent, useMemo, useState } from "react";
import { useClock } from "../usage/clock";
import type { HistoryPoint, HistorySeries, UsageWindow } from "../usage/contract";
import { timeText, usedText, windowLabel } from "../usage/format";
import { buildTrend, nearestPoint, type Trend, trendSpan } from "./trend";

const WIDTH = 288;
const HEIGHT = 44;
const DAY = 24 * 60 * 60;

export function TrendChart({ usageWindow, series }: { usageWindow: UsageWindow; series: HistorySeries | undefined }) {
  const now = useClock((seconds) => seconds - (seconds % 60));
  const span = trendSpan(usageWindow);
  const trend = useMemo(
    () => buildTrend(series ?? { windowId: usageWindow.id, points: [], forecast: null }, span, now),
    [series, usageWindow.id, span, now],
  );
  const [hovered, setHovered] = useState<HistoryPoint>();

  const range = `최근 ${span === DAY ? "24시간" : `${span / DAY}일`}`;
  const title = `${windowLabel(usageWindow)} ${range}`;
  if (trend.segments.flat().length < 2) {
    return <p className="trend-note">{range} 추이는 측정이 쌓이면 표시됩니다</p>;
  }

  const x = (at: number) => ((at - trend.start) / (trend.end - trend.start)) * WIDTH;
  const y = (percent: number) => HEIGHT - (Math.min(percent, 100) / 100) * HEIGHT;
  const path = (points: HistoryPoint[]) =>
    points.map((p, i) => `${i === 0 ? "M" : "L"}${x(p.observedAt).toFixed(1)} ${y(p.usedPercent).toFixed(1)}`).join("");
  const onPointerMove = (event: PointerEvent<SVGSVGElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    const ratio = (event.clientX - box.left) / box.width;
    setHovered(nearestPoint(trend, trend.start + ratio * (trend.end - trend.start)));
  };

  return (
    <figure className="trend">
      <figcaption>
        <span>{range}</span>
        <TrendCaption trend={trend} hovered={hovered} now={now} />
      </figcaption>
      <svg
        viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
        role="img"
        aria-label={describe(title, trend, now)}
        onPointerMove={onPointerMove}
        onPointerLeave={() => setHovered(undefined)}
      >
        <path className="grid" d={`M0 .5H${WIDTH}M0 ${HEIGHT - 0.5}H${WIDTH}`} />
        {trend.resets.map((at) => (
          <path key={at} className="reset" d={`M${x(at).toFixed(1)} 0V${HEIGHT}`} />
        ))}
        {trend.segments.map((points) =>
          points.length > 1 ? (
            <path key={points[0]?.observedAt} className="line" d={path(points)} />
          ) : (
            points.map((p) => <circle key={p.observedAt} className="dot" cx={x(p.observedAt)} cy={y(p.usedPercent)} r="1.5" />)
          ),
        )}
        {trend.forecast && (
          <path
            className="forecast"
            d={`M${x(trend.forecast.from.observedAt)} ${y(trend.forecast.from.usedPercent)}L${x(trend.forecast.at)} ${y(trend.forecast.percent)}`}
          />
        )}
        {hovered && (
          <>
            <path className="crosshair" d={`M${x(hovered.observedAt)} 0V${HEIGHT}`} />
            <circle className="marker" cx={x(hovered.observedAt)} cy={y(hovered.usedPercent)} r="4" />
          </>
        )}
      </svg>
    </figure>
  );
}

function TrendCaption({ trend, hovered, now }: { trend: Trend; hovered: HistoryPoint | undefined; now: number }) {
  if (hovered) {
    return (
      <span className="value">
        {timeText(hovered.observedAt, now)} · {usedText(hovered.usedPercent)}
      </span>
    );
  }
  const text = forecastText(trend, now);
  return text === null ? null : <span className={trend.forecast?.exhausts ? "exhausts" : ""}>{text}</span>;
}

function forecastText({ forecast }: Trend, now: number): string | null {
  if (!forecast) return null;
  return forecast.exhausts
    ? `이 속도면 ${timeText(forecast.at, now)}에 소진`
    : `리셋 때 약 ${Math.round(forecast.percent)}% 예상`;
}

function describe(title: string, trend: Trend, now: number): string {
  const points = trend.segments.flat();
  const values = points.map((p) => p.usedPercent);
  return [
    `${title} 추이`,
    `현재 ${usedText(points.at(-1)?.usedPercent ?? null)}`,
    `최저 ${Math.round(Math.min(...values))}%, 최고 ${Math.round(Math.max(...values))}%`,
    trend.resets.length > 0 ? `리셋 ${trend.resets.length}회` : null,
    forecastText(trend, now),
  ]
    .filter((part) => part !== null)
    .join(". ");
}
