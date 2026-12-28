import { useClock } from "../usage/clock";
import type { UsageWindow } from "../usage/contract";
import { durationText, usedText, windowLabel } from "../usage/format";
import { SEVERITY_TEXT, severity } from "../usage/severity";

export function UsageRow({ usageWindow, countdown = true }: { usageWindow: UsageWindow; countdown?: boolean }) {
  const { usedPercent, resetsAt } = usageWindow;
  const level = severity(usedPercent);
  const text = usedText(usedPercent);
  return (
    <>
      <span className="row">
        <span className="label">{windowLabel(usageWindow)}</span>
        {countdown && resetsAt !== null && <Countdown resetsAt={resetsAt} />}
        <span className="percent">
          {SEVERITY_TEXT[level] !== null && <span className={`badge ${level}`}>{SEVERITY_TEXT[level]}</span>}
          {text}
        </span>
      </span>
      {/* 같은 값이 글자로도 있으므로 스크린 리더에는 막대를 읽어 주지 않는다. */}
      <span className={usedPercent === null ? "bar unknown" : "bar"} aria-hidden="true">
        {usedPercent !== null && <span className={`fill ${level}`} style={{ width: `${Math.min(usedPercent, 100)}%` }} />}
      </span>
    </>
  );
}

export function Countdown({ resetsAt }: { resetsAt: number }) {
  const text = useClock((now) => (resetsAt > now ? `${durationText(resetsAt - now)} 후 리셋` : "리셋됨"));
  return <span className="countdown">{text}</span>;
}
