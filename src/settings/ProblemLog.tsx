import { useRef, useState } from "react";
import { useSource } from "../usage/context";

/** 이상한 알림이나 값의 원인을 찾을 때 사용자가 직접 복사해서 보내는 기록. */
export function ProblemLog() {
  const source = useSource();
  const [text, setText] = useState<string>();
  const [message, setMessage] = useState<string>();
  const area = useRef<HTMLTextAreaElement>(null);

  // 펼칠 때마다 다시 읽어 방금 생긴 일까지 보여준다.
  const load = (open: boolean) => {
    setMessage(undefined);
    if (!open) return;
    source.log().then(setText, (reason: unknown) => {
      // 지난번에 읽은 기록을 지금 것으로 알고 보내지 않게 한다.
      setText(undefined);
      setMessage(`기록을 불러오지 못했습니다. ${String(reason)}`);
    });
  };
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text ?? "");
      setMessage("복사했습니다.");
    } catch {
      area.current?.select();
      setMessage("자동으로 복사하지 못했습니다. 선택된 글을 직접 복사해 주세요.");
    }
  };

  return (
    <details className="advanced" onToggle={(event) => load(event.currentTarget.open)}>
      <summary>문제 기록</summary>
      <fieldset>
        <p>
          이상한 알림이 오거나 값이 맞지 않을 때 원인을 찾는 기록입니다. 이 컴퓨터에만 저장하고 어디에도 보내지 않습니다. 이메일, 작업하던
          폴더, 키는 적지 않습니다.
        </p>
        {text === "" && <p>아직 기록이 없습니다.</p>}
        {text !== undefined && text !== "" && (
          <>
            <textarea ref={area} aria-label="문제 기록" readOnly rows={8} value={text} />
            <button type="button" onClick={() => void copy()}>
              복사
            </button>
          </>
        )}
        {message !== undefined && <output>{message}</output>}
      </fieldset>
    </details>
  );
}
