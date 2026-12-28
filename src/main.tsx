import { isTauri } from "@tauri-apps/api/core";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { SourceContext } from "./usage/context";
import { tauriSource } from "./usage/tauri-source";
import "./styles.css";

const element = document.getElementById("root");
if (!element) throw new Error("index.html에 #root가 없습니다.");
const root = createRoot(element);
const page = location.hash === "#settings" ? "settings" : "widget";

if (isTauri()) {
  root.render(
    <StrictMode>
      <SourceContext value={tauriSource}>
        <App page={page} />
      </SourceContext>
    </StrictMode>,
  );
} else if (import.meta.env.DEV) {
  const { Gallery } = await import("./dev/Gallery");
  root.render(
    <StrictMode>
      <Gallery />
    </StrictMode>,
  );
} else {
  root.render(<p>데스크톱 앱에서만 쓸 수 있습니다.</p>);
}
