import { type ReactNode, type SubmitEvent, useEffect, useState } from "react";
import { useSource } from "../usage/context";
import type { Settings } from "../usage/contract";

/** 봇에게 말을 걸었는지 다시 묻기까지의 간격과, 묻기를 그만두는 때. */
const ASK_EVERY_MS = 1000;
const GIVE_UP_MS = 10 * 60_000;

/** 봇에게 말을 건 사람이 이 화면 앞에 있는 사람인지 확인할 여섯 자리 번호. */
const newCode = () => String(crypto.getRandomValues(new Uint32Array(1))[0]! % 1_000_000).padStart(6, "0");

/** 고른 앱으로 알림을 받기 위해 할 일. */
export function PhoneSetup({ settings }: { settings: Settings }) {
  if (settings.phoneApp === "ntfy") return settings.phoneTopic === null ? null : <Ntfy topic={settings.phoneTopic} />;
  return (
    <div className="phone">
      {settings.telegramBot === null ? <TelegramConnect /> : <Telegram bot={settings.telegramBot} />}
      <p>초기화될 때 컴퓨터와 위젯이 켜져 있어야 바로 옵니다. 초기화되고 한 시간이 지난 뒤에 켜면 휴대폰으로는 오지 않습니다.</p>
    </div>
  );
}

function Ntfy({ topic }: { topic: string }) {
  return (
    <div className="phone">
      <ol>
        <li>휴대폰의 앱 스토어에서 무료 앱 ntfy를 찾아 설치합니다.</li>
        <li>
          앱에서 +를 누르고 채널 이름을 입력합니다.
          <output aria-label="채널 이름">{topic}</output>
        </li>
        <li>
          <Test />
        </li>
      </ol>
      <p>
        미리 예약하므로 컴퓨터가 꺼져 있어도 옵니다. 알림을 꺼도 이미 예약한 것은 올 수 있습니다. 채널 이름을 아는 사람은 이 알림을 볼 수 있어 도구
        이름은 넣지 않습니다.
      </p>
    </div>
  );
}

function Telegram({ bot }: { bot: string }) {
  const source = useSource();
  const [error, setError] = useState<string>();
  const disconnect = () => {
    setError(undefined);
    source.disconnectTelegram().catch((reason: unknown) => setError(String(reason)));
  };
  return (
    <>
      <span>{`@${bot}에 연결되어 있습니다.`}</span>
      <p>
        봇에게 <code>/usage</code>를 보내면 지금 사용량을, <code>/refresh</code>를 보내면 새로 조회해서 답합니다. 나와의 대화에만 답합니다.
      </p>
      <Test>
        <button type="button" onClick={disconnect}>
          텔레그램 연결 해제
        </button>
      </Test>
      {error !== undefined && <p role="alert">연결을 해제하지 못했습니다. {error}</p>}
    </>
  );
}

function TelegramConnect() {
  const source = useSource();
  const [token, setToken] = useState("");
  const [code, setCode] = useState<string>();
  const [bot, setBot] = useState<string>();
  const [error, setError] = useState<string>();

  // 연결되면 설정이 바뀌어 이 화면이 사라진다.
  useEffect(() => {
    if (code === undefined) return undefined;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    const until = Date.now() + GIVE_UP_MS;
    const stop = (reason: string) => {
      setCode(undefined);
      setBot(undefined);
      setError(reason);
    };
    const ask = () => {
      source.connectTelegram(token, code).then(
        (name) => {
          if (stopped) return;
          if (Date.now() > until) return stop("시간이 지나 연결을 그만두었습니다. 다시 눌러 주세요.");
          setBot(name);
          timer = setTimeout(ask, ASK_EVERY_MS);
        },
        (reason: unknown) => {
          if (!stopped) stop(String(reason));
        },
      );
    };
    ask();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [source, token, code]);

  const connect = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    setError(undefined);
    setCode(newCode());
  };
  const open = (name: string, withCode: string | null) => {
    setError(undefined);
    source.openTelegram(name, withCode).catch((reason: unknown) => setError(String(reason)));
  };
  const alert = error !== undefined && <p role="alert">{error}</p>;

  if (code !== undefined && bot !== undefined) {
    return (
      <>
        <output>{`아래 버튼으로 @${bot}을 열고 시작을 누르세요. 누르면 연결됩니다.`}</output>
        <p>휴대폰에서 하거나 시작 버튼이 없으면 봇에게 연결 번호를 보내세요. 다른 사람이 연결하지 못하게 확인하는 번호입니다.</p>
        <output>
          연결 번호 <strong>{code}</strong>
        </output>
        <span className="group">
          <button type="button" onClick={() => open(bot, code)}>
            내 봇 열기
          </button>
          <button
            type="button"
            onClick={() => {
              setCode(undefined);
              setBot(undefined);
            }}
          >
            텔레그램 연결 취소
          </button>
        </span>
        {alert}
      </>
    );
  }
  return (
    <>
      <ol>
        <li>
          텔레그램의 BotFather에게 <code>/newbot</code>을 보내고, 묻는 대로 봇의 이름과 아이디를 정합니다. 아이디는 bot으로 끝나야 합니다.
          <button type="button" onClick={() => open("BotFather", null)}>
            BotFather 열기
          </button>
        </li>
        <li>
          BotFather가 보낸 토큰을 붙여 넣습니다.
          <form className="group" onSubmit={connect}>
            <input
              type="password"
              aria-label="텔레그램 봇 토큰"
              placeholder="토큰"
              autoComplete="off"
              value={token}
              disabled={code !== undefined}
              onChange={(event) => setToken(event.target.value)}
            />
            <button type="submit" disabled={code !== undefined || token.trim() === ""}>
              {code === undefined ? "텔레그램 연결" : "확인하는 중"}
            </button>
          </form>
        </li>
      </ol>
      {alert}
      <p>토큰은 운영체제의 보안 저장소에만 저장합니다.</p>
    </>
  );
}

function Test({ children }: { children?: ReactNode }) {
  const source = useSource();
  const [result, setResult] = useState<string>();
  const [sending, setSending] = useState(false);
  const test = () => {
    setSending(true);
    setResult(undefined);
    source
      .testPhoneAlert()
      .then(
        () => setResult("보냈습니다. 휴대폰을 확인하세요."),
        (reason: unknown) => setResult(`보내지 못했습니다. ${String(reason)}`),
      )
      .finally(() => setSending(false));
  };
  return (
    <>
      <span className="group">
        <button type="button" disabled={sending} onClick={test}>
          시험 알림 보내기
        </button>
        {children}
      </span>
      {result !== undefined && <p role="alert">{result}</p>}
    </>
  );
}
