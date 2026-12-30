import { useCallback, useState } from "react";
import { useClock } from "../usage/clock";
import { Connect, hasAction } from "../usage/Connect";
import type { ConnectStep, Size, UsageSnapshot, UsageWindow } from "../usage/contract";
import { ageText, creditsText, nextStep, providerName, reasonText, TOOL_ACCOUNT } from "../usage/format";
import { useLive } from "../usage/live";
import { activeWindows, severity, shortest, tightest } from "../usage/severity";
import type { Source } from "../usage/source";
import { TrendChart } from "./TrendChart";
import { trendSpan } from "./trend";
import { Countdown, UsageRow } from "./UsageRow";

interface ProviderCardProps {
  snapshot: UsageSnapshot;
  size: Size;
  connecting: ConnectStep | undefined;
  onConnect: () => void;
  /** 그래프를 접었는지. 작은 크기에는 그래프가 없다. */
  collapsed: boolean;
  onToggleTrend: () => void;
}

export function ProviderCard({ snapshot, size, connecting, onConnect, collapsed, onToggleTrend }: ProviderCardProps) {
  const { provider, plan, status, reason, observedAt } = snapshot;
  const windows = activeWindows(snapshot);
  const name = providerName(provider);
  const step = reason === null ? null : nextStep(provider, reason);
  const spending = creditsText(snapshot);
  // 하나만 보이는 작은 크기에서는 도구끼리 견줄 수 있게 같은 기간의 한도를 보여준다.
  const main = size === "small" ? shortest(windows) : tightest(windows);
  // 숨긴 한도가 거의 찼는데 알리지 않으면 아직 넉넉하다고 믿게 된다.
  const hidden = size === "small" ? tightest(windows.filter((window) => window !== main)) : undefined;
  const warning = hidden && severity(hidden.usedPercent) !== "normal" ? hidden : undefined;
  const account = TOOL_ACCOUNT[provider];
  const connect = account !== undefined && (connecting !== undefined || hasAction(reason));

  return (
    <section className={`card ${status}`} aria-label={name}>
      <header>
        <span className={`identity ${provider}`} aria-hidden="true" />
        <h2>{name}</h2>
        {connect ? <span className="plan">{account}</span> : size !== "small" && plan !== null && <span className="plan">{plan}</span>}
        <span className="aside">
          {/* 작은 크기에서는 최신 값의 측정 시각 대신 리셋까지 남은 시간을 보여준다. 오래된 값은 어느 크기에서든 알린다. */}
          {size === "small" && status === "ok"
            ? main?.resetsAt && <Countdown resetsAt={main.resetsAt} />
            : observedAt !== null && <Age observedAt={observedAt} />}
        </span>
        {size !== "small" && main && (
          <button
            type="button"
            className="icon toggle"
            aria-label={`${name} 그래프`}
            title={`그래프 ${collapsed ? "펼치기" : "접기"}`}
            aria-expanded={!collapsed}
            onClick={onToggleTrend}
          >
            <svg viewBox="0 0 16 16" aria-hidden="true">
              <path d={collapsed ? "M4 6l4 4 4-4" : "M4 10l4-4 4 4"} />
            </svg>
          </button>
        )}
      </header>
      {connect && (
        <div className="connect">
          <Connect id={provider} text={reason === null ? "" : reasonText(provider, reason)} reason={reason} step={connecting} onStart={onConnect} />
        </div>
      )}
      {!connect && reason !== null && (
        <p className="reason">
          {reasonText(provider, reason)}
          {step !== null && <span className="step">{step}</span>}
        </p>
      )}
      {size === "small" && main && (
        <div className="window">
          <UsageRow usageWindow={main} countdown={false} />
        </div>
      )}
      {warning && (
        <div className="window">
          {/* 모델 이름이 붙은 한도는 남은 시간까지 넣으면 이름이 잘린다. */}
          <UsageRow usageWindow={warning} countdown={warning.group === null} />
        </div>
      )}
      {size !== "small" && collapsed && windows.map((window) => <DetailedWindow key={window.id} window={window} />)}
      {size === "medium" && !collapsed && main && <SelectableWindows snapshot={snapshot} windows={windows} initial={main.id} />}
      {size === "large" && !collapsed && windows.map((window) => <DetailedWindow key={window.id} snapshot={snapshot} window={window} />)}
      {(size !== "small" || !main) && spending !== "" && <p className="credits">{spending}</p>}
    </section>
  );
}

/** 한도를 고르면 그 한도의 추이를 보여준다. 처음에는 가장 빠듯한 한도를 따라간다. */
function SelectableWindows({ snapshot, windows, initial }: { snapshot: UsageSnapshot; windows: UsageWindow[]; initial: string }) {
  const [chosen, setChosen] = useState<string>();
  const selected = windows.find(({ id }) => id === chosen) ?? windows.find(({ id }) => id === initial);
  return (
    <>
      {windows.map((window) =>
        windows.length === 1 ? (
          <div key={window.id} className="window">
            <UsageRow usageWindow={window} />
          </div>
        ) : (
          <button
            key={window.id}
            type="button"
            className="window"
            aria-pressed={window.id === selected?.id}
            onClick={() => setChosen(window.id)}
          >
            <UsageRow usageWindow={window} />
          </button>
        ),
      )}
      {selected && <WindowTrend snapshot={snapshot} window={selected} />}
    </>
  );
}

/** `snapshot`이 없으면 그래프 없이 막대만 보여준다. */
function DetailedWindow({ snapshot, window }: { snapshot?: UsageSnapshot; window: UsageWindow }) {
  return (
    <div className="window">
      <UsageRow usageWindow={window} />
      {snapshot && <WindowTrend snapshot={snapshot} window={window} />}
    </div>
  );
}

function WindowTrend({ snapshot: { provider }, window }: { snapshot: UsageSnapshot; window: UsageWindow }) {
  const span = trendSpan(window);
  const history = useLive(useCallback((source: Source) => source.history(provider, span), [provider, span]));
  if (history.kind === "loading") return <div className="trend-loading" />;
  const series = history.kind === "ready" ? history.value.find(({ windowId }) => windowId === window.id) : undefined;
  return <TrendChart usageWindow={window} series={series} />;
}

function Age({ observedAt }: { observedAt: number }) {
  return <span className="age">{useClock((now) => ageText(now - observedAt))}</span>;
}
