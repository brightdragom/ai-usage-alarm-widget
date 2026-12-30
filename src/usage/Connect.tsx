import { type ReactNode, useState } from "react";
import { useSource } from "./context";
import type { ConnectStep, Reason } from "./contract";
import { providerName } from "./format";

const STEP_TEXT: Record<ConnectStep, string> = {
  checking: "확인하는 중입니다",
  installing: "설치하는 중입니다. 몇 분 걸릴 수 있습니다",
  signing_in: "열린 브라우저에서 로그인을 마쳐 주세요",
};

/** 버튼 한 번으로 해결할 수 있는 상태와 버튼의 이름. */
const ACTIONS: Partial<Record<Reason, string>> = {
  not_installed: "설치하고 로그인",
  not_signed_in: "로그인",
  cli_outdated: "업데이트",
};

interface ConnectProps {
  id: string;
  text: string;
  reason: Reason | null;
  step: ConnectStep | undefined;
  onStart?: () => void;
  /** 진행 중이 아닐 때 상태와 버튼 사이에 보여줄 설명. */
  children?: ReactNode;
}

/** 터미널을 열지 않고 설치, 로그인, 업데이트를 끝낸다. 진행 상태는 앱이 갖고 있어 창을 닫았다 열어도 이어진다. */
export function Connect({ id, text, reason, step, onStart, children }: ConnectProps) {
  const source = useSource();
  const [error, setError] = useState<string>();
  const name = providerName(id);
  const label = reason === null ? undefined : ACTIONS[reason];
  const run = (action: Promise<void>) => {
    setError(undefined);
    action.catch((failure: unknown) => setError(String(failure)));
  };
  const start = () => {
    onStart?.();
    run(source.connectTool(id));
  };
  return (
    <>
      <output className="state">{step ? STEP_TEXT[step] : text}</output>
      {!step && children}
      {step ? (
        <button type="button" className="text-button" aria-label={`${name} 취소`} onClick={() => run(source.cancelConnectTool(id))}>
          취소
        </button>
      ) : (
        label !== undefined && (
          <button type="button" className="text-button" aria-label={`${name} ${label}`} onClick={start}>
            {label}
          </button>
        )
      )}
      {error !== undefined && <p role="alert">{error}</p>}
    </>
  );
}

/** 아직 연결하지 않았는지. */
export const needsConnecting = (reason: Reason | null) => reason === "not_installed" || reason === "not_signed_in";

export const hasAction = (reason: Reason | null) => reason !== null && reason in ACTIONS;
