import { useSyncExternalStore } from "react";

const unixNow = () => Math.floor(Date.now() / 1000);

function everySecond(onTick: () => void) {
  const timer = setInterval(onTick, 1000);
  return () => clearInterval(timer);
}

/** 현재 시각(유닉스 초)에서 화면에 필요한 값만 뽑는다. 매초 확인하지만 뽑은 값이 바뀔 때만 다시 그린다. */
export function useClock<T extends string | number>(select: (now: number) => T): T {
  return useSyncExternalStore(everySecond, () => select(unixNow()));
}
