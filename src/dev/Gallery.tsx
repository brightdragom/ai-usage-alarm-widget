import { App } from "../App";
import { SourceContext } from "../usage/context";
import { type Settings, SIZES, type Theme, type UsageSnapshot } from "../usage/contract";
import { devCases, devSettings, devSource } from "./fixtures";
import "./gallery.css";

const find = (name: string) => devCases.find(([other]) => other === name)?.[1];
const typical = ["claude-code/cli-model-scoped-and-credits", "codex/additional-limit", "openai-api/over-budget"]
  .map(find)
  .filter((snapshot) => snapshot !== undefined);

interface SampleProps {
  title: string;
  snapshots: UsageSnapshot[];
  size: (typeof SIZES)[number];
  theme: Theme;
  changes?: Partial<Settings>;
}

function Sample({ title, snapshots, size, theme, changes }: SampleProps) {
  return (
    <figure className="sample">
      <figcaption>{title}</figcaption>
      <SourceContext value={devSource(snapshots, { ...devSettings, size, theme, ...changes })}>
        <App page="widget" />
      </SourceContext>
    </figure>
  );
}

/** 연결된 도구와 로그인할 도구를 하나씩 담는다. */
const connecting = [
  ["claude-code/cli-model-scoped-and-credits", "claude-code"],
  ["codex/not-signed-in", "codex"],
  ["openai-api/over-budget", "openai-api"],
].flatMap(([name = "", provider = ""]) => {
  const snapshot = find(name);
  return snapshot ? [{ ...snapshot, provider }] : [];
});

/** 아무것도 연결하지 않은 처음 화면. Codex만 데스크톱 앱에서 찾은 경우다. */
const firstRun = connecting.flatMap((snapshot) => {
  const missing = find("valid/not-installed");
  if (snapshot.provider === "openai-api" || !missing) return [];
  return [snapshot.provider === "codex" ? snapshot : { ...missing, provider: snapshot.provider }];
});

/** 도구가 오래되어 사용량을 읽지 못하는 화면. */
const outdated = connecting.map((snapshot): UsageSnapshot => (snapshot.provider === "codex" ? { ...snapshot, reason: "cli_outdated" } : snapshot));

/** 짧은 한도는 넉넉한데 다른 한도가 거의 찬 도구들. 작은 크기에서 한 줄이 더 나온다. */
const nearlyFull = ["claude-code/both-windows", "claude-code/cli-model-scoped-and-credits", "codex/both-windows-with-credits"].flatMap((name, index) => {
  const snapshot = find(name);
  if (!snapshot) return [];
  const windows = snapshot.windows.map((window, at) => ({ ...window, usedPercent: at === 0 ? 2 : at === snapshot.windows.length - 1 ? [100, 97, 82][index]! : 40 }));
  return [{ ...snapshot, windows }];
});

/** 브라우저에서 여는 개발용 화면. `?theme=dark`로 테마를, `#settings`로 설정 화면을 고른다. */
export function Gallery() {
  const theme: Theme = new URLSearchParams(location.search).get("theme") === "dark" ? "dark" : "light";
  if (location.hash === "#settings") {
    return (
      <SourceContext value={devSource(connecting, { ...devSettings, theme, apiBudgets: { "openai-api": 20 } })}>
        <App page="settings" />
      </SourceContext>
    );
  }
  return (
    <div className={`gallery ${theme}`}>
      {SIZES.map((size) => (
        <Sample key={size} title={size} snapshots={typical} size={size} theme={theme} />
      ))}
      {SIZES.map((size) => (
        <Sample key={size} title={`가로: ${size}`} snapshots={typical} size={size} theme={theme} changes={{ layout: "horizontal", collapsedTrends: ["codex"] }} />
      ))}
      {(["vertical", "horizontal"] as const).map((layout) => (
        <Sample key={layout} title={`거의 찬 7일 한도: ${layout}`} snapshots={nearlyFull} size="small" theme={theme} changes={{ layout }} />
      ))}
      {SIZES.map((size) => (
        <Sample key={size} title={`처음 실행: ${size}`} snapshots={firstRun} size={size} theme={theme} />
      ))}
      {SIZES.map((size) => (
        <Sample key={size} title={`오래된 도구: ${size}`} snapshots={outdated} size={size} theme={theme} />
      ))}
      {devCases.map(([name, snapshot]) => (
        <Sample key={name} title={name} snapshots={[snapshot]} size="medium" theme={theme} />
      ))}
    </div>
  );
}
