// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { App } from "./App";
import { devCases, devSettings, devSource } from "./dev/fixtures";
import { SourceContext } from "./usage/context";
import type { ConnectStep, Settings, UsageSnapshot } from "./usage/contract";
import type { Source } from "./usage/source";

beforeAll(() => {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      disconnect() {}
    },
  );
});
afterEach(cleanup);

const snapshotOf = (name: string): UsageSnapshot => {
  const found = devCases.find(([other]) => other === name);
  if (!found) throw new Error(`${name} 픽스처가 없음`);
  return found[1];
};

function show(snapshots: UsageSnapshot[], settings: Partial<Settings> = {}, overrides: Partial<Source> = {}, page: "widget" | "settings" = "widget") {
  const source = { ...devSource(snapshots, { ...devSettings, ...settings }), ...overrides };
  render(
    <SourceContext value={source}>
      <App page={page} />
    </SourceContext>,
  );
}

test.each(devCases)("%s: 세 크기로 그린다", async (_name, snapshot) => {
  const expected = /^(Claude Code|ChatGPT · Codex|OpenAI API|Claude API)$/;
  for (const size of ["small", "medium", "large"] as const) {
    show([snapshot], { size });
    // oxlint-disable-next-line no-await-in-loop -- 화면을 하나씩 확인한다
    expect(await screen.findByText(expected)).toBeTruthy();
    cleanup();
  }
});

test("설치하지 않은 도구는 다른 도구가 있으면 숨긴다", async () => {
  show([snapshotOf("claude-code/both-windows"), snapshotOf("valid/not-installed")]);
  expect(await screen.findAllByRole("heading", { level: 2 })).toHaveLength(1);
});

test("로그아웃 상태에서는 값 대신 할 일을 보여준다", async () => {
  show([snapshotOf("codex/not-signed-in")]);
  expect(await screen.findByText("로그인이 필요합니다")).toBeTruthy();
  expect(screen.getByText("ChatGPT 계정")).toBeTruthy();
  expect(screen.getByRole("button", { name: "ChatGPT · Codex 로그인" })).toBeTruthy();
});

test("작은 크기는 도구마다 기간이 가장 짧은 한도만, 오래된 값이면 측정 시각도 보여준다", async () => {
  // 첫 도구는 7일 한도를, 둘째 도구는 5시간 한도를 더 많이 썼다.
  show([snapshotOf("claude-code/both-windows"), snapshotOf("codex/both-windows-with-credits")], { size: "small" });
  expect(await screen.findAllByText("5시간")).toHaveLength(2);
  expect(screen.getByText("사용 24%")).toBeTruthy();
  expect(screen.getByText("사용 34%")).toBeTruthy();
  expect(screen.queryByText("7일")).toBeNull();
  expect(screen.queryByText(/전 측정/)).toBeNull();
  cleanup();
  show([snapshotOf("claude-code/source-idle")], { size: "small" });
  expect(await screen.findByText(/전 측정/)).toBeTruthy();
  cleanup();
  show([snapshotOf("claude-code/seven-day-only")], { size: "small" });
  expect(await screen.findByText("7일")).toBeTruthy();
});

/** 작은 크기로 그렸을 때 한도마다 나오는 줄. */
async function rows(snapshot: UsageSnapshot) {
  show([snapshot], { size: "small" });
  await screen.findByText("5시간");
  const found = screen.getAllByText(/^사용 |^—$/).map((element) => element.closest(".row")?.textContent);
  cleanup();
  return found;
}

test("작은 크기는 거의 찬 다른 한도가 있을 때만 한 줄 더 보여준다", async () => {
  const both = snapshotOf("claude-code/both-windows");
  const [short, long] = both.windows;
  if (!short || !long) throw new Error("한도 두 개가 필요함");
  const used = (first: number, second: number | null, third = 0): UsageSnapshot => ({
    ...both,
    windows: [
      { ...short, usedPercent: first },
      { ...long, usedPercent: second },
      { ...long, id: "seven_day_opus", group: "Opus", usedPercent: third },
    ],
  });
  expect(await rows(used(2, 79.9))).toEqual(["5시간사용 2%"]);
  expect(await rows(used(2, null))).toEqual(["5시간사용 2%"]);
  expect(await rows(used(96, 50))).toEqual(["5시간위험사용 96%"]);
  expect(await rows(used(2, 80))).toEqual(["5시간사용 2%", expect.stringMatching(/^7일.+ 후 리셋주의사용 80%$/)]);
  // 여럿이면 가장 빠듯한 것 하나만.
  expect(await rows(used(2, 85, 100))).toEqual(["5시간사용 2%", "Opus 7일위험사용 100%"]);
});

test("위험 단계는 글자로도 표시한다", async () => {
  show([snapshotOf("claude-code/gateway-spend-limit")]);
  expect(await screen.findByText("위험")).toBeTruthy();
  expect(screen.getByText("사용 104%")).toBeTruthy();
});

test("한도를 고르면 그 한도의 추이로 바뀐다", async () => {
  show([snapshotOf("claude-code/both-windows")]);
  expect(await screen.findByRole("img", { name: /^7일/ })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: /5시간/ }));
  expect(await screen.findByRole("img", { name: /^5시간/ })).toBeTruthy();
});

test("그래프를 도구마다 접고 펼치며, 그 선택을 저장한다", async () => {
  const updateSettings = vi.fn<Source["updateSettings"]>(async (next) => next);
  show([snapshotOf("claude-code/both-windows"), snapshotOf("codex/both-windows-with-credits")], {}, { updateSettings });
  expect(await screen.findAllByRole("img")).toHaveLength(2);
  fireEvent.click(screen.getByRole("button", { name: "Claude Code 그래프", expanded: true }));
  expect(updateSettings).toHaveBeenLastCalledWith({ ...devSettings, collapsedTrends: ["claude-code"] });
  // 막대는 남고, 접은 동안에는 한도를 골라도 바뀌는 것이 없으므로 단추가 아니다.
  await waitFor(() => expect(screen.getAllByRole("img")).toHaveLength(1));
  expect(screen.getByText("사용 41%")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /사용 41%/ })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Claude Code 그래프", expanded: false }));
  expect(updateSettings).toHaveBeenLastCalledWith({ ...devSettings, collapsedTrends: [] });
  cleanup();
  show([snapshotOf("claude-code/both-windows")], { size: "small" });
  expect(await screen.findByText("사용 24%")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /그래프/ })).toBeNull();
});

test.each([
  [1920, "small", "repeat(3, var(--card))"],
  [1920, "medium", "repeat(3, var(--card))"],
  [1024, "medium", "repeat(3, var(--card))"],
  [800, "medium", "repeat(2, var(--card))"],
  [300, "medium", "repeat(1, var(--card))"],
] as const)("가로 배치: 너비 %i인 화면에서 %s 크기", async (availWidth, size, columns) => {
  const display = vi.spyOn(window.screen, "availWidth", "get").mockReturnValue(availWidth);
  show(["claude-code/both-windows", "codex/both-windows-with-credits", "openai-api/over-budget"].map(snapshotOf), { size, layout: "horizontal" });
  const heading = await within(document.body).findByRole("heading", { name: "Claude Code" });
  expect(heading.closest<HTMLElement>(".cards")?.style.gridTemplateColumns).toBe(columns);
  display.mockRestore();
});

test("최소화하면 사라지고, 트레이 아이콘에 마우스를 올린 동안에만 보인다", async () => {
  const listeners = new Set<(peeking: boolean) => void>();
  const peek = (peeking: boolean) => act(() => listeners.forEach((listener) => listener(peeking)));
  const updateSettings = vi.fn<Source["updateSettings"]>(async (next) => next);
  show([snapshotOf("claude-code/both-windows")], {}, {
    updateSettings,
    onPeekChanged: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  });
  await screen.findByText("사용 41%");
  fireEvent.click(screen.getByRole("button", { name: "최소화" }));
  expect(updateSettings).toHaveBeenLastCalledWith({ ...devSettings, visible: false });
  expect(screen.queryByText("사용 41%")).toBeNull();
  peek(true);
  expect(await screen.findByText("사용 41%")).toBeTruthy();
  peek(false);
  expect(screen.queryByText("사용 41%")).toBeNull();
  peek(true);
  fireEvent.click(await screen.findByRole("button", { name: "계속 보이기" }));
  expect(updateSettings).toHaveBeenLastCalledWith(devSettings);
});

test("사용량이 바뀌면 다시 읽는다", async () => {
  const listeners = new Set<() => void>();
  const snapshots = vi
    .fn<Source["snapshots"]>()
    .mockResolvedValueOnce([snapshotOf("claude-code/both-windows")])
    .mockResolvedValue([snapshotOf("claude-code/gateway-spend-limit")]);
  show([], {}, {
    snapshots,
    onUsageChanged: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  });
  await screen.findByText("사용 41%");
  for (const listener of listeners) listener();
  expect(await screen.findByText("사용 104%")).toBeTruthy();
});

test("불러오지 못하면 이유를 보여주고, 숨기면 아무것도 그리지 않는다", async () => {
  show([], {}, { snapshots: async () => { throw new Error("연결 끊김"); } });
  expect((await screen.findByRole("alert")).textContent).toContain("연결 끊김");
  cleanup();
  const snapshots = vi.fn<Source["snapshots"]>();
  const settings = vi.fn<Source["settings"]>().mockResolvedValue({ ...devSettings, visible: false });
  show([], {}, { snapshots, settings });
  await waitFor(() => expect(settings).toHaveBeenCalled());
  expect(screen.queryByRole("main")).toBeNull();
  expect(snapshots).not.toHaveBeenCalled();
});

test("설정을 바꾸면 전체 설정을 저장한다", async () => {
  const updateSettings = vi.fn<Source["updateSettings"]>(async (next) => next);
  show([snapshotOf("codex/not-signed-in")], {}, { updateSettings }, "settings");
  fireEvent.click(await screen.findByLabelText("ChatGPT · Codex"));
  expect(updateSettings).toHaveBeenLastCalledWith({ ...devSettings, hiddenProviders: ["codex"] });
  fireEvent.click(screen.getByLabelText("50%"));
  expect(updateSettings.mock.lastCall?.[0].alertPercents).toEqual([50, 80, 95]);

  const path = screen.getByLabelText("ChatGPT · Codex 실행 파일 경로");
  fireEvent.change(path, { target: { value: " /opt/codex " } });
  fireEvent.blur(path);
  expect(updateSettings.mock.lastCall?.[0].programs).toEqual({ codex: "/opt/codex" });
});

test("연결한 도구가 없으면 설정을 열지 않고 위젯에서 바로 연결한다", async () => {
  const connectTool = vi.fn<Source["connectTool"]>().mockRejectedValueOnce("설치하지 못했습니다").mockResolvedValue();
  show([{ ...snapshotOf("valid/not-installed"), provider: "claude-code" }, snapshotOf("codex/not-signed-in")], {}, { connectTool });
  fireEvent.click(await screen.findByRole("button", { name: "Claude Code 설치하고 로그인" }));
  expect((await screen.findByRole("alert")).textContent).toBe("설치하지 못했습니다");
  fireEvent.click(screen.getByRole("button", { name: "ChatGPT · Codex 로그인" }));
  expect(connectTool.mock.calls).toEqual([["claude-code"], ["codex"]]);
});

test("다른 도구가 먼저 연결돼도, 연결하는 중이거나 실패한 도구는 위젯에 남는다", async () => {
  const listeners = new Set<() => void>();
  let steps: Record<string, ConnectStep> = {};
  const failure: { reject?: (reason: string) => void } = {};
  const missing = { ...snapshotOf("valid/not-installed"), provider: "codex" };
  let snapshots = [{ ...missing, provider: "claude-code" }, missing];
  const cancelConnectTool = vi.fn<Source["cancelConnectTool"]>().mockResolvedValue();
  show([], {}, {
    snapshots: async () => snapshots,
    connecting: async () => steps,
    connectTool: () => new Promise((_resolve, reject) => { failure.reject = reject; }),
    cancelConnectTool,
    onUsageChanged: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  });
  fireEvent.click(await screen.findByRole("button", { name: "ChatGPT · Codex 설치하고 로그인" }));
  steps = { codex: "installing" };
  snapshots = [snapshotOf("claude-code/both-windows"), missing];
  act(() => listeners.forEach((listener) => listener()));
  expect(await screen.findByText("사용 41%")).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: "ChatGPT · Codex 취소" }));
  expect(cancelConnectTool).toHaveBeenCalledWith("codex");

  steps = {};
  act(() => {
    failure.reject?.("설치하지 못했습니다");
    listeners.forEach((listener) => listener());
  });
  expect((await screen.findByRole("alert")).textContent).toBe("설치하지 못했습니다");
  expect(await screen.findByRole("button", { name: "ChatGPT · Codex 설치하고 로그인" })).toBeTruthy();
});

test("설정에서 도구를 설치하고 로그인하며, 단계를 보여주고 취소할 수 있다", async () => {
  const listeners = new Set<() => void>();
  let steps: Record<string, ConnectStep> = {};
  const move = (next: Record<string, ConnectStep>) => {
    steps = next;
    act(() => listeners.forEach((listener) => listener()));
  };
  const connectTool = vi.fn<Source["connectTool"]>().mockRejectedValueOnce("설치하지 못했습니다").mockResolvedValue();
  const cancelConnectTool = vi.fn<Source["cancelConnectTool"]>().mockResolvedValue();
  const missing = { ...snapshotOf("valid/not-installed"), provider: "claude-code" };
  show([missing, snapshotOf("codex/not-signed-in")], {}, {
    connectTool,
    cancelConnectTool,
    connecting: async () => steps,
    onUsageChanged: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  }, "settings");

  const install = await screen.findByRole("button", { name: "Claude Code 설치하고 로그인" });
  expect(install.textContent).toBe("설치하고 로그인");
  expect(screen.getByText(/Anthropic의 공식 프로그램을 내려받아/)).toBeTruthy();
  expect(screen.getByRole("button", { name: "ChatGPT · Codex 로그인" }).textContent).toBe("로그인");

  fireEvent.click(install);
  expect((await screen.findByRole("alert")).textContent).toBe("설치하지 못했습니다");
  fireEvent.click(install);
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  expect(connectTool.mock.calls).toEqual([["claude-code"], ["claude-code"]]);

  move({ "claude-code": "installing" });
  expect(await screen.findByText(/설치하는 중입니다/)).toBeTruthy();
  move({ "claude-code": "signing_in" });
  expect(await screen.findByText(/브라우저에서 로그인을 마쳐/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Claude Code 취소" }));
  expect(cancelConnectTool).toHaveBeenCalledWith("claude-code");
  move({});
  expect(await screen.findByRole("button", { name: "Claude Code 설치하고 로그인" })).toBeTruthy();
});

test("오래된 도구는 위젯과 설정에서 바로 업데이트한다", async () => {
  const connectTool = vi.fn<Source["connectTool"]>().mockResolvedValue();
  const outdated: UsageSnapshot = { ...snapshotOf("codex/not-signed-in"), reason: "cli_outdated" };
  const missing: UsageSnapshot = { ...snapshotOf("valid/not-installed"), provider: "claude-code" };
  show([outdated, missing], {}, { connectTool });
  const update = await screen.findByRole("button", { name: "ChatGPT · Codex 업데이트" });
  expect(screen.getByText("도구를 업데이트해야 합니다")).toBeTruthy();
  expect(screen.queryByText(/연결하면 사용량이 나타납니다/), "이미 연결해 쓰던 도구다").toBeNull();
  expect(screen.queryByText("Claude Code")).toBeNull();
  fireEvent.click(update);
  cleanup();

  show([outdated], {}, { connectTool }, "settings");
  expect(await screen.findByText(/OpenAI의 공식 프로그램이 오래된 버전입니다/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "ChatGPT · Codex 업데이트" }));
  expect(connectTool.mock.calls).toEqual([["codex"], ["codex"]]);
});

test("최근 알림을 휴대폰으로 보냈는지와 함께 보여준다", async () => {
  const at = Date.UTC(2025, 1, 1, 13, 30) / 1000;
  const reset = { at, title: "Claude Code 한도가 초기화됐습니다", body: "5시간 한도 · 사용 90% → 1%", resetAt: at - 5 * 3600, phone: "too_old" as const };
  const recentAlerts = vi.fn<Source["recentAlerts"]>().mockResolvedValueOnce([]).mockResolvedValue([reset, { ...reset, resetAt: null, phone: null }]);
  const listeners = new Set<() => void>();
  const onUsageChanged = (listener: () => void) => {
    listeners.add(listener);
    return () => listeners.delete(listener);
  };
  show([], {}, { recentAlerts, onUsageChanged }, "settings");
  expect(await screen.findByText("아직 보낸 알림이 없습니다.")).toBeTruthy();

  act(() => listeners.forEach((listener) => listener()));
  const titles = await screen.findAllByText(reset.title);
  const items = titles.map((title) => title.closest("li")).filter((item) => item !== null);
  expect(items).toHaveLength(2);
  const [late, plain] = items.map((item) => item.textContent);
  expect(late).toContain(reset.body);
  expect(late).toMatch(/초기화 예정이던 시각: \d+월 \d+일 \d\d:30/);
  expect(late).toContain("휴대폰으로는 보내지 않음");
  expect(plain).not.toMatch(/예정|휴대폰/);
});

test("설정에서 버전을 확인하고 초기화 알림을 바꾼다", async () => {
  const updateSettings = vi.fn<Source["updateSettings"]>(async (next) => next);
  show([], {}, { updateSettings, version: async () => "1.2.3" }, "settings");
  expect(await screen.findByText("버전 1.2.3")).toBeTruthy();
  fireEvent.change(screen.getByLabelText("초기화 알림"), { target: { value: "off" } });
  expect(updateSettings).toHaveBeenLastCalledWith({ ...devSettings, resetAlerts: "off" });
  await waitFor(() => expect(screen.getByLabelText<HTMLInputElement>("초기화를 휴대폰으로도 알림").disabled).toBe(true));
});

test("문제 기록을 펼치면 읽어 오고 복사한다", async () => {
  const writeText = vi.fn<(text: string) => Promise<void>>().mockRejectedValueOnce(new Error("막힘")).mockResolvedValue();
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  const log = vi.fn<Source["log"]>().mockResolvedValueOnce("").mockResolvedValue("첫 줄\n둘째 줄\n");
  show([], {}, { log }, "settings");
  const details = (await screen.findByText("문제 기록")).closest("details");
  if (!details) throw new Error("접는 영역이 없음");
  expect(log).not.toHaveBeenCalled();
  const open = (to: boolean) => act(() => void (details.open = to));
  open(true);
  expect(await screen.findByText("아직 기록이 없습니다.")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "복사" })).toBeNull();

  open(false);
  await waitFor(() => expect(details.open).toBe(false));
  await new Promise((done) => setTimeout(done));
  open(true);
  const area = await screen.findByLabelText<HTMLTextAreaElement>("문제 기록");
  fireEvent.click(screen.getByRole("button", { name: "복사" }));
  expect(await screen.findByText(/직접 복사해 주세요/)).toBeTruthy();
  expect(area.selectionEnd).toBe("첫 줄\n둘째 줄\n".length);
  fireEvent.click(screen.getByRole("button", { name: "복사" }));
  expect(await screen.findByText("복사했습니다.")).toBeTruthy();
  expect(writeText).toHaveBeenLastCalledWith("첫 줄\n둘째 줄\n");
  expect(log).toHaveBeenCalledTimes(2);

  // 다시 읽지 못했으면 옛 기록을 지금 것처럼 복사하게 두지 않는다.
  log.mockRejectedValue("읽을 수 없음");
  open(false);
  await waitFor(() => expect(details.open).toBe(false));
  await new Promise((done) => setTimeout(done));
  open(true);
  expect(await screen.findByText(/기록을 불러오지 못했습니다/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "복사" })).toBeNull();
  Reflect.deleteProperty(navigator, "clipboard");
});

test("바닥날 예상과 조회 중단 알림을 따로 끈다", async () => {
  const updateSettings = vi.fn<Source["updateSettings"]>(async (next) => next);
  show([], {}, { updateSettings }, "settings");
  fireEvent.click(await screen.findByLabelText("이 속도면 초기화 전에 바닥날 것 같을 때 알림"));
  expect(updateSettings).toHaveBeenLastCalledWith({ ...devSettings, runOutAlerts: false });
  fireEvent.click(screen.getByLabelText("로그인이 풀리거나 조회가 멈추면 알림"));
  expect(updateSettings).toHaveBeenLastCalledWith({ ...devSettings, runOutAlerts: false, stoppedAlerts: false });
});

const phoneAlerts = () => screen.findByLabelText("초기화를 휴대폰으로도 알림");

test("휴대폰 알림을 ntfy로 받으면 채널 이름이 나오고 시험해 볼 수 있다", async () => {
  // 채널은 앱이 만들어 돌려준다.
  const updateSettings = vi.fn<Source["updateSettings"]>(async (next) => ({ ...next, phoneTopic: next.phoneApp === "ntfy" ? "ai-test-test-test" : null }));
  const testPhoneAlert = vi.fn<Source["testPhoneAlert"]>(async () => undefined);
  show([], {}, { updateSettings, testPhoneAlert }, "settings");
  const phone = await phoneAlerts();
  expect(screen.queryByLabelText("휴대폰에서 받을 앱")).toBeNull();
  fireEvent.click(phone);
  fireEvent.change(await screen.findByLabelText("휴대폰에서 받을 앱"), { target: { value: "ntfy" } });
  expect((await screen.findByLabelText("채널 이름")).textContent).toBe("ai-test-test-test");
  fireEvent.click(screen.getByText("시험 알림 보내기"));
  expect(await screen.findByText("보냈습니다. 휴대폰을 확인하세요.")).toBeTruthy();
  testPhoneAlert.mockRejectedValue("알림 서버에 연결하지 못했습니다");
  fireEvent.click(screen.getByText("시험 알림 보내기"));
  expect((await screen.findByRole("alert")).textContent).toContain("알림 서버에 연결하지 못했습니다");
});

test("텔레그램 봇을 연결하고, 시작을 누를 때까지 기다리고, 해제한다", async () => {
  const listeners = new Set<(settings: Settings) => void>();
  const publish = (telegramBot: string | null) => {
    const next = { ...devSettings, phoneAlerts: true, telegramBot };
    act(() => listeners.forEach((listener) => listener(next)));
    return next;
  };
  let started = false;
  const connectTelegram = vi
    .fn<Source["connectTelegram"]>(async () => {
      if (started) publish("my_usage_bot");
      return "my_usage_bot";
    })
    .mockRejectedValueOnce("토큰이 맞지 않습니다");
  const openTelegram = vi.fn<Source["openTelegram"]>(async () => undefined);
  const disconnectTelegram = vi.fn<Source["disconnectTelegram"]>(async () => publish(null));
  show([], { phoneAlerts: true }, {
    connectTelegram,
    disconnectTelegram,
    openTelegram,
    onSettingsChanged: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  }, "settings");

  fireEvent.click(await screen.findByRole("button", { name: "BotFather 열기" }));
  expect(openTelegram).toHaveBeenLastCalledWith("BotFather", null);
  const token = screen.getByLabelText<HTMLInputElement>("텔레그램 봇 토큰");
  expect(token.type).toBe("password");
  expect(buttonNamed("텔레그램 연결").disabled).toBe(true);
  fireEvent.change(token, { target: { value: "test-token" } });
  fireEvent.click(buttonNamed("텔레그램 연결"));
  expect((await screen.findByRole("alert")).textContent).toBe("토큰이 맞지 않습니다");

  fireEvent.click(buttonNamed("텔레그램 연결"));
  expect(await screen.findByText(/@my_usage_bot을 열고 시작을 누르세요/)).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.click(buttonNamed("내 봇 열기"));
  const code = screen.getByText(/^\d{6}$/).textContent;
  expect(openTelegram).toHaveBeenLastCalledWith("my_usage_bot", code);
  expect(connectTelegram).toHaveBeenLastCalledWith("test-token", code);

  // 취소하면 더 묻지 않는다.
  fireEvent.click(buttonNamed("텔레그램 연결 취소"));
  const calls = connectTelegram.mock.calls.length;
  await new Promise((resolve) => setTimeout(resolve, 1200));
  expect(connectTelegram).toHaveBeenCalledTimes(calls);

  fireEvent.click(buttonNamed("텔레그램 연결"));
  await screen.findByText(/시작을 누르세요/);
  const newCode = screen.getByText(/^\d{6}$/).textContent;
  started = true;
  expect(await screen.findByText("@my_usage_bot에 연결되어 있습니다.", {}, { timeout: 3000 })).toBeTruthy();
  expect(screen.getByText("/usage")).toBeTruthy();
  expect(connectTelegram).toHaveBeenLastCalledWith("test-token", newCode);
  expect(document.body.innerHTML).not.toContain("test-token");
  fireEvent.click(buttonNamed("시험 알림 보내기"));
  expect(await screen.findByText("보냈습니다. 휴대폰을 확인하세요.")).toBeTruthy();

  fireEvent.click(buttonNamed("텔레그램 연결 해제"));
  expect(await screen.findByLabelText<HTMLInputElement>("텔레그램 봇 토큰")).toHaveProperty("value", "");
});

const buttonNamed = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const orderedTools = () => screen.getAllByRole("button", { name: / 위로$/ }).map((up) => up.getAttribute("aria-label")?.replace(" 위로", ""));

test("연결한 도구에는 설치나 로그인 단추를 보여주지 않는다", async () => {
  show([snapshotOf("codex/both-windows-with-credits")], {}, {}, "settings");
  expect(await screen.findByText("연결됨")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /^ChatGPT · Codex (?!위로|아래로)/ })).toBeNull();
});

test("도구의 순서를 바꾼다", async () => {
  const updateSettings = vi.fn<Source["updateSettings"]>(async (next) => next);
  // 앞 버전에 있던 도구가 설정에 남아 있어도 보여주지 않는다.
  show([], { providerOrder: ["antigravity", "codex"] }, { updateSettings }, "settings");
  await screen.findByText("도구");
  expect(orderedTools()).toEqual(["ChatGPT · Codex", "Claude Code"]);
  expect(buttonNamed("ChatGPT · Codex 위로").disabled).toBe(true);
  expect(buttonNamed("Claude Code 아래로").disabled).toBe(true);

  fireEvent.click(buttonNamed("ChatGPT · Codex 아래로"));
  expect(updateSettings).toHaveBeenLastCalledWith({ ...devSettings, providerOrder: ["claude-code", "codex"] });
  expect(orderedTools()).toEqual(["Claude Code", "ChatGPT · Codex"]);
  // 끝까지 옮기면 누른 단추가 꺼지므로 반대쪽 단추로 이어서 누를 수 있어야 한다.
  await waitFor(() => expect(document.activeElement).toBe(buttonNamed("ChatGPT · Codex 위로")));
});

const advanced = async () => (await screen.findByText("고급")).closest("details") as HTMLDetailsElement;

test("statusline 연결은 고급에 접어 두고, 이미 연결했으면 펼친다", async () => {
  show([], {}, {}, "settings");
  const folded = await advanced();
  expect(await within(folded).findByText(/statusline/)).toBeTruthy();
  expect(folded.open).toBe(false);
  cleanup();
  show([], {}, { connection: async () => "connected" }, "settings");
  const unfolded = await advanced();
  await waitFor(() => expect(unfolded.open).toBe(true));
  expect(within(unfolded).getByRole("button", { name: "연결 해제" })).toBeTruthy();
});

test("statusline 연결 실패를 알리고 상태를 유지한다", async () => {
  const setConnected = vi.fn<Source["setConnected"]>().mockRejectedValue(new Error("해석할 수 없음"));
  show([], {}, { setConnected }, "settings");
  const button = await screen.findByRole("button", { name: "Claude Code에 연결" });
  await waitFor(() => expect(button.hasAttribute("disabled")).toBe(false));
  fireEvent.click(button);
  const group = screen.getByRole("group", { name: /터미널에서/ });
  expect((await within(group).findByRole("alert")).textContent).toContain("해석할 수 없음");
  expect(screen.getByRole("button", { name: "Claude Code에 연결" })).toBeTruthy();
});

test("예산이 없는 API는 작은 크기에서도 지출액을 보여준다", async () => {
  show([snapshotOf("openai-api/no-spend-no-budget")], { size: "small" });
  expect(await screen.findByText("이번 달 지출 $0")).toBeTruthy();
});

test("API 키를 등록하면 입력란을 비우고, 예산을 정하고, 지울 수 있다", async () => {
  const listeners = new Set<(settings: Settings) => void>();
  const publish = (apiBudgets: Settings["apiBudgets"]) => {
    const next = { ...devSettings, apiBudgets };
    act(() => listeners.forEach((listener) => listener(next)));
    return next;
  };
  const setApiKey = vi.fn<Source["setApiKey"]>().mockRejectedValueOnce("키체인이 잠겨 있음").mockImplementation(async (id) => publish({ [id]: null }));
  const deleteApiKey = vi.fn<Source["deleteApiKey"]>(async () => publish({}));
  const updateSettings = vi.fn<Source["updateSettings"]>(async (next) => next);
  show([], {}, {
    setApiKey,
    deleteApiKey,
    updateSettings,
    onSettingsChanged: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  }, "settings");

  const key = await screen.findByLabelText<HTMLInputElement>("OpenAI API Admin 키");
  expect(key.type).toBe("password");
  const register = within(key.closest("form") as HTMLElement).getByRole("button", { name: "등록" });
  expect(register.hasAttribute("disabled")).toBe(true);
  fireEvent.change(key, { target: { value: "test-key" } });
  fireEvent.click(register);
  expect((await screen.findByText(/키체인이 잠겨 있음/)).textContent).toContain("저장하지 못했습니다");
  fireEvent.click(register);

  const budget = await screen.findByLabelText("OpenAI API 월 예산(달러)");
  expect(setApiKey).toHaveBeenLastCalledWith("openai-api", "test-key");
  expect(document.body.innerHTML).not.toContain("test-key");
  fireEvent.change(budget, { target: { value: "120" } });
  fireEvent.blur(budget);
  expect(updateSettings.mock.lastCall?.[0].apiBudgets).toEqual({ "openai-api": 120 });

  fireEvent.click(screen.getByRole("button", { name: "키 삭제" }));
  expect(await screen.findByLabelText("OpenAI API Admin 키")).toBeTruthy();
  expect(deleteApiKey).toHaveBeenCalledWith("openai-api");
});
