import { type ReactNode, useEffect, useRef } from "react";
import { useSource } from "../usage/context";
import type { Settings, UsageSnapshot } from "../usage/contract";
import { type Live, loadSnapshots, useLive } from "../usage/live";
import { ProviderCard } from "./ProviderCard";

export function Widget({ settings }: { settings: Settings }) {
  const source = useSource();
  const state = useLive(loadSnapshots);
  const root = useRef<HTMLElement>(null);

  // 창은 투명하므로 내용보다 크면 보이지 않는 부분이 뒤쪽 클릭을 막는다.
  useEffect(() => {
    const element = root.current;
    if (!element) return undefined;
    const observer = new ResizeObserver(() => void source.fitWidget(Math.ceil(element.getBoundingClientRect().height)));
    observer.observe(element);
    return () => observer.disconnect();
  }, [source]);

  return (
    <main ref={root} className={`widget ${settings.size}`} data-theme={settings.theme} data-tauri-drag-region="deep">
      <div className="toolbar">
        <h1>AI 사용량</h1>
        <IconButton label="지금 새로고침" onClick={() => source.refresh()}>
          <path d="M13 8a5 5 0 1 1-1.6-3.7M13 2v3h-3" />
        </IconButton>
        <IconButton label="설정" onClick={() => source.openSettings()}>
          <path d="M2 4.5h7M12 4.5h2M2 11.5h2M7 11.5h7" />
          <circle cx="10.5" cy="4.5" r="1.5" />
          <circle cx="5.5" cy="11.5" r="1.5" />
        </IconButton>
      </div>
      <Content state={state} size={settings.size} />
    </main>
  );
}

function Content({ state, size }: { state: Live<UsageSnapshot[]>; size: Settings["size"] }) {
  if (state.kind === "loading") return <p className="message">불러오는 중</p>;
  if (state.kind === "failed") {
    return (
      <p className="message" role="alert">
        사용량을 불러오지 못했습니다. {state.message}
      </p>
    );
  }
  if (state.value.length === 0) return <p className="message">도구를 조회하는 중입니다</p>;

  // 쓰지 않는 도구가 자리를 차지하지 않게 한다. 설치 여부는 설정 화면에서 보인다.
  const installed = state.value.filter(({ reason }) => reason !== "not_installed");
  if (installed.length === 0) return <Welcome />;
  return installed.map((snapshot) => <ProviderCard key={snapshot.provider} snapshot={snapshot} size={size} />);
}

function Welcome() {
  const source = useSource();
  return (
    <div className="message">
      <p>아직 연결한 도구가 없습니다.</p>
      <button type="button" className="text-button" onClick={() => void source.openSettings()}>
        도구 연결하기
      </button>
    </div>
  );
}

function IconButton({ label, onClick, children }: { label: string; onClick: () => Promise<void>; children: ReactNode }) {
  return (
    <button type="button" className="icon" aria-label={label} title={label} onClick={() => void onClick()}>
      <svg viewBox="0 0 16 16" aria-hidden="true">
        {children}
      </svg>
    </button>
  );
}
