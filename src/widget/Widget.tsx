import { type ReactNode, useEffect, useRef, useState } from "react";
import { needsConnecting } from "../usage/Connect";
import { useSource } from "../usage/context";
import type { Settings, UsageSnapshot } from "../usage/contract";
import { type Live, loadConnecting, loadSnapshots, useLive } from "../usage/live";
import { ProviderCard } from "./ProviderCard";

/** 도구 하나의 너비와 간격. styles.css의 --card, column-gap과 같다. */
const CARD = { small: 216, medium: 288, large: 288 };
const CARD_GAP = 33;
/** 위젯의 안쪽 여백과 화면 가장자리에 남겨 두는 여백. */
const MARGIN = 80;

/** 가로로 놓을 때 한 줄에 들어가는 도구의 수. 화면보다 넓어지면 다음 줄로 넘긴다. */
const columnsFor = (count: number, size: Settings["size"]) =>
  Math.max(1, Math.min(count, Math.floor((screen.availWidth - MARGIN + CARD_GAP) / (CARD[size] + CARD_GAP))));

export function Widget({ settings, onChange }: { settings: Settings; onChange: (settings: Settings) => void }) {
  const source = useSource();
  const state = useLive(loadSnapshots);
  const root = useRef<HTMLElement>(null);

  // 창은 투명하므로 내용보다 크면 보이지 않는 부분이 뒤쪽 클릭을 막는다.
  useEffect(() => {
    const element = root.current;
    if (!element) return undefined;
    const observer = new ResizeObserver(() => {
      const { width, height } = element.getBoundingClientRect();
      void source.fitWidget(Math.ceil(width), Math.ceil(height));
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [source]);

  return (
    <main ref={root} className={`widget ${settings.size} ${settings.layout}`} data-theme={settings.theme} data-tauri-drag-region={settings.visible ? "deep" : undefined}>
      <div className="toolbar">
        <h1>AI 사용량</h1>
        <IconButton label="지금 새로고침" onClick={() => void source.refresh()}>
          <path d="M13 8a5 5 0 1 1-1.6-3.7M13 2v3h-3" />
        </IconButton>
        <IconButton label="설정" onClick={() => void source.openSettings()}>
          <path d="M2 4.5h7M12 4.5h2M2 11.5h2M7 11.5h7" />
          <circle cx="10.5" cy="4.5" r="1.5" />
          <circle cx="5.5" cy="11.5" r="1.5" />
        </IconButton>
        {settings.visible ? (
          <IconButton label="최소화" onClick={() => onChange({ ...settings, visible: false })}>
            <path d="M3 11.5h10" />
          </IconButton>
        ) : (
          <IconButton label="계속 보이기" onClick={() => onChange({ ...settings, visible: true })}>
            <path d="M3 3h10v10H3z" />
          </IconButton>
        )}
      </div>
      <Content state={state} settings={settings} onChange={onChange} />
    </main>
  );
}

interface ContentProps {
  state: Live<UsageSnapshot[]>;
  settings: Settings;
  onChange: (settings: Settings) => void;
}

function Content({ state, settings, onChange }: ContentProps) {
  const { size, layout, collapsedTrends } = settings;
  const connecting = useLive(loadConnecting);
  const steps = connecting.kind === "ready" ? connecting.value : {};
  // 여기서 연결을 시도한 도구는 실패해도 이유와 버튼이 사라지지 않게 남겨 둔다.
  const [tried, setTried] = useState<string[]>([]);
  if (state.kind === "loading") return <p className="message">불러오는 중</p>;
  if (state.kind === "failed") {
    return (
      <p className="message" role="alert">
        사용량을 불러오지 못했습니다. {state.message}
      </p>
    );
  }
  if (state.value.length === 0) return <p className="message">도구를 조회하는 중입니다</p>;

  // 하나라도 연결했으면 쓰지 않는 도구가 자리를 차지하지 않게 한다. 나머지는 설정에서 연결한다.
  const started = state.value.some(({ reason }) => !needsConnecting(reason));
  const shown = state.value.filter(({ provider, reason }) => !started || reason !== "not_installed" || steps[provider] || tried.includes(provider));
  return (
    <>
      {!started && <p className="message">연결하면 사용량이 나타납니다. 설치할 때는 도구를 만든 회사의 공식 프로그램을 내려받습니다.</p>}
      <div className="cards" style={layout === "horizontal" ? { gridTemplateColumns: `repeat(${columnsFor(shown.length, size)}, var(--card))` } : undefined}>
        {shown.map((snapshot) => {
          const { provider } = snapshot;
          const collapsed = collapsedTrends.includes(provider);
          return (
            <ProviderCard
              key={provider}
              snapshot={snapshot}
              size={size}
              connecting={steps[provider]}
              onConnect={() => setTried((before) => [...before, provider])}
              collapsed={collapsed}
              onToggleTrend={() =>
                onChange({ ...settings, collapsedTrends: collapsed ? collapsedTrends.filter((id) => id !== provider) : [...collapsedTrends, provider] })
              }
            />
          );
        })}
      </div>
    </>
  );
}

function IconButton({ label, onClick, children }: { label: string; onClick: () => void; children: ReactNode }) {
  return (
    <button type="button" className="icon" aria-label={label} title={label} onClick={onClick}>
      <svg viewBox="0 0 16 16" aria-hidden="true">
        {children}
      </svg>
    </button>
  );
}
