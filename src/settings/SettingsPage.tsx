import { type ReactNode, type SubmitEvent, useEffect, useState } from "react";
import { useSource } from "../usage/context";
import { type Connection, type ConnectStep, type Reason, type Settings, SIZES, THEMES } from "../usage/contract";
import { API_IDS, nextStep, providerName, reasonText, TOOL_IDS } from "../usage/format";
import { loadConnecting, loadSnapshots, useLive } from "../usage/live";

const SIZE_TEXT = { small: "작게", medium: "보통", large: "크게" };
const THEME_TEXT = { system: "시스템 설정 따르기", light: "밝게", dark: "어둡게" };
const INTERVALS = [1, 2, 5, 10, 30];
const ALERTS = [50, 80, 90, 95];

const toggle = <T,>(list: T[], item: T, on: boolean) => (on ? [...list, item] : list.filter((other) => other !== item));

export function SettingsPage({ settings, onChange }: { settings: Settings; onChange: (settings: Settings) => void }) {
  const set = (changes: Partial<Settings>) => onChange({ ...settings, ...changes });

  return (
    <main className="settings" data-theme={settings.theme}>
      <h1>설정</h1>

      <fieldset>
        <legend>화면</legend>
        <Choice label="크기" value={settings.size} options={SIZES.map((size) => [size, SIZE_TEXT[size]])} onChange={(size) => set({ size })} />
        <Choice label="테마" value={settings.theme} options={THEMES.map((theme) => [theme, THEME_TEXT[theme]])} onChange={(theme) => set({ theme })} />
        <Check label="위젯 표시" checked={settings.visible} onChange={(visible) => set({ visible })} />
        <Check label="항상 다른 창 위에 표시" checked={settings.alwaysOnTop} onChange={(alwaysOnTop) => set({ alwaysOnTop })} />
        <Autostart />
      </fieldset>

      <fieldset>
        <legend>갱신과 알림</legend>
        <Choice
          label="조회 간격"
          value={String(settings.pollIntervalSecs / 60)}
          options={INTERVALS.map((minutes) => [String(minutes), `${minutes}분`])}
          onChange={(minutes) => set({ pollIntervalSecs: Number(minutes) * 60 })}
        />
        <div className="field">
          <span>사용률 알림</span>
          <span className="group">
            {ALERTS.map((percent) => (
              <Check
                key={percent}
                label={`${percent}%`}
                checked={settings.alertPercents.includes(percent)}
                onChange={(on) => set({ alertPercents: toggle(settings.alertPercents, percent, on).toSorted((a, b) => a - b) })}
              />
            ))}
          </span>
        </div>
      </fieldset>

      <Tools settings={settings} set={set} />
      <Apis settings={settings} onChange={onChange} />
      <StatuslineConnection />
    </main>
  );
}

interface ProviderState {
  text: string;
  reason: Reason | null;
}

function useProviderState(settings: Settings): (id: string) => ProviderState {
  const live = useLive(loadSnapshots);
  const snapshots = live.kind === "ready" ? live.value : [];
  return (id) => {
    if (settings.hiddenProviders.includes(id)) return { text: "숨김", reason: null };
    const snapshot = snapshots.find(({ provider }) => provider === id);
    if (!snapshot) return { text: "조회 중", reason: null };
    const { reason } = snapshot;
    return { text: reason === null ? "연결됨" : reasonText(id, reason), reason };
  };
}

const TOOL_HELP: Record<string, string> = {
  "claude-code": "Claude 웹, 데스크톱 앱, Claude Code가 함께 쓰는 한도입니다.",
  codex: "Codex가 알려주는 ChatGPT 플랜의 한도입니다.",
  antigravity: "Google Antigravity의 한도입니다. Gemini 앱의 채팅은 포함되지 않습니다.",
};
/** 설치할 프로그램을 누가 만들었는지 누르기 전에 알린다. */
const TOOL_MAKER: Record<string, string> = { "claude-code": "Anthropic", codex: "OpenAI", antigravity: "Google" };

const STEP_TEXT: Record<ConnectStep, string> = {
  checking: "확인하는 중입니다",
  installing: "설치하는 중입니다. 몇 분 걸릴 수 있습니다",
  signing_in: "열린 브라우저에서 로그인을 마쳐 주세요",
};

/** 터미널을 열지 않고 설치와 로그인을 끝낸다. 진행 상태는 앱이 갖고 있어 설정 창을 닫았다 열어도 이어진다. */
function Connect({ id, state, step }: { id: string; state: ProviderState; step: ConnectStep | undefined }) {
  const source = useSource();
  const [error, setError] = useState<string>();
  const name = providerName(id);
  const install = state.reason === "not_installed";
  const label = install ? "설치하고 로그인" : "로그인";
  const run = (action: Promise<void>) => {
    setError(undefined);
    action.catch((reason: unknown) => setError(String(reason)));
  };
  return (
    <>
      <output className="state">
        {step ? STEP_TEXT[step] : state.text}
      </output>
      {!step && install && (
        <span className="state">{TOOL_MAKER[id]}의 공식 프로그램을 내려받아 이 컴퓨터에 설치한 뒤 브라우저에서 로그인합니다.</span>
      )}
      {step ? (
        <button type="button" aria-label={`${name} 취소`} onClick={() => run(source.cancelConnectTool(id))}>
          취소
        </button>
      ) : (
        (install || state.reason === "not_signed_in") && (
          <button type="button" aria-label={`${name} ${label}`} onClick={() => run(source.connectTool(id))}>
            {label}
          </button>
        )
      )}
      {error !== undefined && <p role="alert">{error}</p>}
    </>
  );
}

function Tools({ settings, set }: { settings: Settings; set: (changes: Partial<Settings>) => void }) {
  const state = useProviderState(settings);
  const connecting = useLive(loadConnecting);
  const steps = connecting.kind === "ready" ? connecting.value : {};
  const setProgram = (id: string, path: string) => {
    const { [id]: _previous, ...others } = settings.programs;
    set({ programs: path === "" ? others : { ...others, [id]: path } });
  };

  return (
    <fieldset>
      <legend>도구</legend>
      {TOOL_IDS.map((id) => (
        <div key={id} className="tool">
          <Check
            label={providerName(id)}
            checked={!settings.hiddenProviders.includes(id)}
            onChange={(on) => set({ hiddenProviders: toggle(settings.hiddenProviders, id, !on) })}
          />
          <span className="state">{TOOL_HELP[id]}</span>
          <Connect id={id} state={state(id)} step={steps[id]} />
          <details open={settings.programs[id] !== undefined}>
            <summary>실행 파일 직접 지정</summary>
            <input
              // 다른 곳에서 설정이 바뀌면 입력란도 새 값으로 바꾼다.
              key={settings.programs[id] ?? ""}
              type="text"
              aria-label={`${providerName(id)} 실행 파일 경로`}
              placeholder="실행 파일 경로 (비워 두면 자동으로 찾기)"
              defaultValue={settings.programs[id] ?? ""}
              onBlur={(event) => {
                const path = event.target.value.trim();
                if (path !== (settings.programs[id] ?? "")) setProgram(id, path);
              }}
            />
          </details>
        </div>
      ))}
    </fieldset>
  );
}

const KEY_HELP: Record<string, string> = {
  "openai-api": "OpenAI 조직의 Admin 키가 필요합니다. 일반 API 키로는 비용을 볼 수 없습니다.",
  "claude-api": "Claude Console 조직의 Admin 키가 필요합니다. 개인 계정은 먼저 Console에서 조직을 만들어야 합니다.",
};

function Apis({ settings, onChange }: { settings: Settings; onChange: (settings: Settings) => void }) {
  const state = useProviderState(settings);
  const stateText = (id: string) => {
    const { text, reason } = state(id);
    const step = reason === null ? null : nextStep(id, reason);
    return step === null ? text : `${text}. ${step}`;
  };
  return (
    <fieldset>
      <legend>API 지출 (선택)</legend>
      <p>이번 달 지출을 한 시간마다 조회해 월 예산과 비교합니다. 키는 운영체제의 보안 저장소에만 저장합니다. 예산을 바꾸거나 키를 지우면 그 API의 추이는 새로 시작합니다.</p>
      {API_IDS.map((id) => {
        const budget = settings.apiBudgets[id];
        return budget === undefined ? (
          <ApiRegistration key={id} id={id} />
        ) : (
          <Api
            key={id}
            id={id}
            state={stateText(id)}
            budget={budget}
            setBudget={(next) => onChange({ ...settings, apiBudgets: { ...settings.apiBudgets, [id]: next } })}
          />
        );
      })}
    </fieldset>
  );
}

/** 바뀐 설정은 settings-changed로 돌아온다. */
function ApiRegistration({ id }: { id: string }) {
  const source = useSource();
  const [key, setKey] = useState("");
  const [error, setError] = useState<string>();
  const save = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    setError(undefined);
    source.setApiKey(id, key).then(
      () => setKey(""),
      (reason: unknown) => setError(String(reason)),
    );
  };
  return (
    <form className="tool" onSubmit={save}>
      <span>{providerName(id)}</span>
      <span className="state">{KEY_HELP[id]}</span>
      <span className="group">
        <input
          type="password"
          aria-label={`${providerName(id)} Admin 키`}
          placeholder="Admin 키"
          autoComplete="off"
          value={key}
          onChange={(event) => setKey(event.target.value)}
        />
        <button type="submit" disabled={key.trim() === ""}>
          등록
        </button>
      </span>
      {error !== undefined && <p role="alert">키를 저장하지 못했습니다. {error}</p>}
    </form>
  );
}

function Api({ id, state, budget, setBudget }: { id: string; state: string; budget: number | null; setBudget: (budget: number | null) => void }) {
  const source = useSource();
  const [error, setError] = useState<string>();
  return (
    <div className="tool">
      <span>{providerName(id)}</span>
      <span className="state">{state}</span>
      <span className="group">
        <label className="group">
          월 예산 $
          <input
            key={budget}
            type="number"
            min="1"
            step="any"
            aria-label={`${providerName(id)} 월 예산(달러)`}
            placeholder="없음"
            defaultValue={budget ?? ""}
            onBlur={(event) => {
              const next = event.target.valueAsNumber > 0 ? event.target.valueAsNumber : null;
              if (next !== budget) setBudget(next);
            }}
          />
        </label>
        <button
          type="button"
          onClick={() => {
            setError(undefined);
            source.deleteApiKey(id).catch((reason: unknown) => setError(String(reason)));
          }}
        >
          키 삭제
        </button>
      </span>
      {error !== undefined && <p role="alert">키를 지우지 못했습니다. {error}</p>}
    </div>
  );
}

const CONNECTION_TEXT: Record<Connection, string> = {
  connected: "연결되어 있습니다. 해제하면 원래 설정으로 되돌립니다.",
  replaces_command: "지금 쓰는 statusline 명령은 그대로 이어서 실행합니다. 설정 파일을 바꾸기 전에 사본을 남깁니다.",
  not_connected: "Claude Code 설정 파일에 statusline 명령을 추가합니다. 바꾸기 전에 사본을 남깁니다.",
};

function StatuslineConnection() {
  const source = useSource();
  const [connection, setConnection] = useState<Connection>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    source.connection().then(setConnection, (reason: unknown) => setError(String(reason)));
  }, [source]);

  const connected = connection === "connected";
  const change = () => {
    setError(undefined);
    source.setConnected(!connected).then(setConnection, (reason: unknown) => setError(String(reason)));
  };
  return (
    <fieldset>
      <legend>터미널에서 더 빠르게 갱신 (선택)</legend>
      <p>터미널에서 Claude Code를 쓸 때 응답이 끝날 때마다 값을 받습니다. 연결하지 않아도 정해진 간격으로 조회합니다.</p>
      {connection && <p>{CONNECTION_TEXT[connection]}</p>}
      {error !== undefined && <p role="alert">{error}</p>}
      <button type="button" disabled={!connection} onClick={change}>
        {connected ? "연결 해제" : "Claude Code에 연결"}
      </button>
    </fieldset>
  );
}

function Autostart() {
  const source = useSource();
  const [enabled, setEnabled] = useState<boolean>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    source.autostart().then(setEnabled, (reason: unknown) => setError(String(reason)));
  }, [source]);
  const change = (on: boolean) => {
    setError(undefined);
    source.setAutostart(on).then(setEnabled, (reason: unknown) => setError(String(reason)));
  };
  return (
    <>
      <Check label="로그인할 때 자동으로 시작" checked={enabled ?? false} disabled={enabled === undefined} onChange={change} />
      {error !== undefined && <p role="alert">자동 시작을 바꾸지 못했습니다. {error}</p>}
    </>
  );
}

function Check(props: { label: ReactNode; checked: boolean; disabled?: boolean; onChange: (checked: boolean) => void }) {
  return (
    <label className="check">
      <input
        type="checkbox"
        checked={props.checked}
        disabled={props.disabled}
        onChange={(event) => props.onChange(event.target.checked)}
      />
      {props.label}
    </label>
  );
}

function Choice<T extends string>(props: { label: string; value: T; options: [T, string][]; onChange: (value: T) => void }) {
  return (
    <label className="field">
      <span>{props.label}</span>
      <select value={props.value} onChange={(event) => props.onChange(event.target.value as T)}>
        {props.options.map(([value, text]) => (
          <option key={value} value={value}>
            {text}
          </option>
        ))}
      </select>
    </label>
  );
}
