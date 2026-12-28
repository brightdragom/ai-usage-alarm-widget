import { App } from "../App";
import { SourceContext } from "../usage/context";
import { type Settings, SIZES, type Theme, type UsageSnapshot } from "../usage/contract";
import { devCases, devSettings, devSource } from "./fixtures";
import "./gallery.css";

const find = (name: string) => devCases.find(([other]) => other === name)?.[1];
const typical = ["claude-code/cli-model-scoped-and-credits", "codex/additional-limit", "antigravity/cli-signed-out", "openai-api/over-budget"]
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

/** 연결된 도구, 로그인할 도구, 설치할 도구를 하나씩 담는다. */
const connecting = [
  ["claude-code/cli-model-scoped-and-credits", "claude-code"],
  ["codex/not-signed-in", "codex"],
  ["valid/not-installed", "antigravity"],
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
      {SIZES.map((size) => (
        <Sample key={size} title={`처음 실행: ${size}`} snapshots={firstRun} size={size} theme={theme} />
      ))}
      {devCases.map(([name, snapshot]) => (
        <Sample key={name} title={name} snapshots={[snapshot]} size="medium" theme={theme} />
      ))}
    </div>
  );
}
