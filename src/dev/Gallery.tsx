import { App } from "../App";
import { SourceContext } from "../usage/context";
import { SIZES, type Theme, type UsageSnapshot } from "../usage/contract";
import { devCases, devSettings, devSource } from "./fixtures";
import "./gallery.css";

const find = (name: string) => devCases.find(([other]) => other === name)?.[1];
const typical = ["claude-code/cli-model-scoped-and-credits", "codex/additional-limit", "antigravity/cli-signed-out", "openai-api/over-budget"]
  .map(find)
  .filter((snapshot) => snapshot !== undefined);

function Sample({ title, snapshots, size, theme }: { title: string; snapshots: UsageSnapshot[]; size: (typeof SIZES)[number]; theme: Theme }) {
  return (
    <figure className="sample">
      <figcaption>{title}</figcaption>
      <SourceContext value={devSource(snapshots, { ...devSettings, size, theme })}>
        <App page="widget" />
      </SourceContext>
    </figure>
  );
}

/** 브라우저에서 여는 개발용 화면. `?theme=dark`로 테마를, `#settings`로 설정 화면을 고른다. */
export function Gallery() {
  const theme: Theme = new URLSearchParams(location.search).get("theme") === "dark" ? "dark" : "light";
  if (location.hash === "#settings") {
    return (
      <SourceContext value={devSource(typical, { ...devSettings, theme, apiBudgets: { "openai-api": 20 } })}>
        <App page="settings" />
      </SourceContext>
    );
  }
  return (
    <div className={`gallery ${theme}`}>
      {SIZES.map((size) => (
        <Sample key={size} title={size} snapshots={typical} size={size} theme={theme} />
      ))}
      {devCases.map(([name, snapshot]) => (
        <Sample key={name} title={name} snapshots={[snapshot]} size="medium" theme={theme} />
      ))}
    </div>
  );
}
