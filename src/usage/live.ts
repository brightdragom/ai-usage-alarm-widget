import { useEffect, useState } from "react";
import { useSource } from "./context";
import type { Source } from "./source";

export type Live<T> = { kind: "loading" } | { kind: "failed"; message: string } | { kind: "ready"; value: T };

/** 값을 읽고 사용량이 바뀔 때마다 다시 읽는다. `load`는 렌더링마다 새로 만들지 않아야 한다. */
export function useLive<T>(load: (source: Source) => Promise<T>): Live<T> {
  const source = useSource();
  const [state, setState] = useState<Live<T>>({ kind: "loading" });
  useEffect(() => {
    let active = true;
    const reload = () => {
      load(source).then(
        (value) => active && setState({ kind: "ready", value }),
        (error: unknown) => active && setState({ kind: "failed", message: String(error) }),
      );
    };
    // 읽는 사이에 바뀐 값을 놓치지 않도록 구독을 먼저 한다.
    const unsubscribe = source.onUsageChanged(reload);
    reload();
    return () => {
      active = false;
      unsubscribe();
    };
  }, [source, load]);
  return state;
}

export const loadSnapshots = (source: Source) => source.snapshots();
export const loadConnecting = (source: Source) => source.connecting();
