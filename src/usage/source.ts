import type { Connection, ConnectStep, HistorySeries, SentAlert, Settings, UsageSnapshot } from "./contract";

/** 화면이 앱의 나머지 부분과 만나는 유일한 통로. 이름과 페이로드는 contracts/ipc.md를 따른다. */
export interface Source {
  snapshots: () => Promise<UsageSnapshot[]>;
  history: (provider: string, spanSecs: number) => Promise<HistorySeries[]>;
  refresh: () => Promise<void>;
  /** 최근에 보낸 알림. 새것이 앞에 온다. */
  recentAlerts: () => Promise<SentAlert[]>;
  /** 이 컴퓨터에만 남는 문제 기록. 오래된 것이 앞에 온다. */
  log: () => Promise<string>;
  settings: () => Promise<Settings>;
  updateSettings: (settings: Settings) => Promise<Settings>;
  /** 키는 저장만 할 수 있고 다시 읽을 수 없다. */
  setApiKey: (provider: string, key: string) => Promise<Settings>;
  deleteApiKey: (provider: string) => Promise<Settings>;
  /** 없거나 오래됐으면 설치하고 로그인하게 한다. 끝나거나 취소할 때까지 기다린다. */
  connectTool: (provider: string) => Promise<void>;
  cancelConnectTool: (provider: string) => Promise<void>;
  /** 연결하는 중인 도구. */
  connecting: () => Promise<Record<string, ConnectStep>>;
  autostart: () => Promise<boolean>;
  setAutostart: (enabled: boolean) => Promise<boolean>;
  connection: () => Promise<Connection>;
  setConnected: (connected: boolean) => Promise<Connection>;
  /** 휴대폰에 시험 알림을 보낸다. */
  testPhoneAlert: () => Promise<void>;
  /** 봇의 아이디를 돌려준다. 사용자가 봇에게 말을 걸기 전이면 아직 연결되지 않으므로 다시 부른다. */
  connectTelegram: (token: string, code: string) => Promise<string>;
  disconnectTelegram: () => Promise<Settings>;
  /** 텔레그램의 대화를 브라우저로 연다. `code`를 주면 시작을 누를 때 봇에게 그 번호가 간다. */
  openTelegram: (name: string, code: string | null) => Promise<void>;
  openSettings: () => Promise<void>;
  /** 앱의 버전. */
  version: () => Promise<string>;
  fitWidget: (width: number, height: number) => Promise<void>;
  /** 구독을 끝내는 함수를 돌려준다. */
  onUsageChanged: (listener: () => void) => () => void;
  onSettingsChanged: (listener: (settings: Settings) => void) => () => void;
  /** 최소화한 위젯을 트레이 아이콘 옆에 잠깐 띄우거나 다시 숨길 때. */
  onPeekChanged: (listener: (peeking: boolean) => void) => () => void;
}
