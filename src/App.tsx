import { useEffect, useState } from "react";
import { SettingsPage } from "./settings/SettingsPage";
import { useSource } from "./usage/context";
import type { Settings } from "./usage/contract";
import { Widget } from "./widget/Widget";

/** 위젯 창과 설정 창이 같은 페이지를 쓰고 주소로 구분한다. */
export function App({ page }: { page: "widget" | "settings" }) {
  const source = useSource();
  const [settings, setSettings] = useState<Settings>();
  const [peeking, setPeeking] = useState(false);
  const [error, setError] = useState<string>();

  useEffect(() => {
    const unsubscribe = source.onSettingsChanged(setSettings);
    source.settings().then(setSettings, (reason: unknown) => setError(String(reason)));
    return unsubscribe;
  }, [source]);

  useEffect(() => source.onPeekChanged(setPeeking), [source]);

  if (error !== undefined) return <p role="alert">설정을 다루지 못했습니다. {error}</p>;
  if (!settings) return null;
  const change = (next: Settings) => {
    setSettings(next);
    source.updateSettings(next).then(setSettings, (reason: unknown) => setError(String(reason)));
  };
  if (page === "settings") return <SettingsPage settings={settings} onChange={change} />;
  // 최소화한 동안에는 타이머와 렌더링을 모두 멈춘다.
  return settings.visible || peeking ? <Widget settings={settings} onChange={change} /> : null;
}
