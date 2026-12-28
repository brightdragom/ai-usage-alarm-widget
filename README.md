# AI Usage Widget

Claude Code, Codex(ChatGPT 플랜), Antigravity(구 Gemini CLI)의 **사용률, 남은 한도, 리셋 시각**을 바탕화면에서 한눈에 보는 위젯입니다.
Windows와 macOS에서 동작합니다.

![작게, 보통, 크게 세 가지 크기의 위젯](docs/images/widget-sizes.png)

*예시 데이터로 찍은 화면입니다.*

- 지금 얼마나 썼고 얼마나 남았는지, 언제 리셋되는지 봅니다.
- 추이 그래프로 이 속도면 리셋 전에 바닥날지 미리 압니다.
- 80%, 95%를 넘으면 알려줍니다. 비율은 바꿀 수 있습니다.
- 항상 다른 창 위에 띄우거나, 숨기고 트레이(메뉴 막대)에서만 볼 수 있습니다.

## 무엇을 보여주나

| 도구 | 보여주는 것 | 필요한 것 |
|---|---|---|
| Claude Code | 5시간, 7일, 모델별 한도와 추가 사용 금액 | Claude 구독 계정 |
| Codex | 기간별 한도와 크레딧 잔액 | ChatGPT 계정 |
| Antigravity | 모델군별 한도 | Google 계정 |
| OpenAI API, Claude API (선택) | 이번 달 지출과 월 예산 대비 비율 | 조직의 Admin 키 |

Claude는 웹과 데스크톱 앱에서 쓴 것까지 [한 한도](docs/install.md#무엇이-설치되고-무엇이-보이나)로 보여줍니다. Gemini 앱의 채팅 한도는 공식 조회 방법이 없어 보여주지 않습니다.

## 시작하기

1. [설치 파일을 받아 설치합니다.](docs/install.md)
2. 위젯을 엽니다. 이미 쓰고 있는 도구는 스스로 찾아 표시합니다.
3. 나머지는 설정에서 **설치하고 로그인**을 누릅니다. 터미널은 쓰지 않아도 됩니다.

자세한 내용은 문서에 있습니다.

- **[설치](docs/install.md)**: 내려받기, 보안 경고, 도구 연결, 업데이트, 제거
- **[사용 설명서](docs/usage.md)**: 화면 읽는 법, 설정, API 지출, 문제 해결

## 개인정보와 안전

- 다른 도구의 로그인 정보나 토큰을 읽지 않습니다. 공식 CLI에게 사용량을 물어보고 그 답만 씁니다.
- 사용량은 내 컴퓨터에만 저장합니다. 이메일, 계정 ID, 작업 경로는 저장하지 않습니다.
- 직접 입력한 API 키는 macOS 키체인이나 Windows 자격 증명 관리자에만 저장합니다.
- 모르는 값은 0%가 아니라 `—`로 표시하고, 언제 측정한 값인지 함께 보여줍니다.

## 어디까지 확인했나

버전 0.1.0이고 아직 정식 배포 전입니다. 2026-12-28 기준입니다.

| | 상태 |
|---|---|
| Windows | GitHub의 Windows Server 2025에서 설치, 표시, 이동, 설정, 제거를 자동으로 시험합니다. 개인 PC의 Windows 10과 11에서는 아직 확인하지 않았습니다 |
| macOS | Apple Silicon용 설치 파일이 만들어지는 것까지 확인했습니다. 실제 Mac에서는 아직 실행해 보지 않았습니다 |
| Claude Code | 실제 계정의 `/usage` 화면과 값이 일치하는 것을 확인했습니다 |
| Codex, Antigravity, API 지출 | 공식 문서와 예시 응답으로 만들었습니다. 로그인한 실제 계정과는 아직 대조하지 못했습니다 |

설치 파일에 서명이 없어 처음 열 때 운영체제가 경고합니다. 남은 일은 [로드맵](docs/roadmap.md)에 있습니다.

## 개발

Node 24 이상과 Rust가 필요합니다. Tauri 2, React, TypeScript로 만들었습니다.

```bash
npm ci
npm run dev                      # 브라우저에서 예시 데이터로 화면 보기
npm run tauri dev                # 앱으로 실행
node scripts/check.cjs           # 전체 검사
```

| 경로 | 내용 |
|---|---|
| `crates/usage-core/` | 도구별 조회, 이력, 예측, 알림 판단 |
| `crates/usage-bridge/` | Claude Code의 statusline에서 값을 받는 작은 프로그램 |
| `src/` | 위젯과 설정 화면 |
| `src-tauri/` | 창, 트레이, 자동 시작, 설치 파일 |
| `contracts/`, `fixtures/` | 데이터 형식과 도구별 예시 응답 |

구조와 지켜야 할 규칙은 [CLAUDE.md](CLAUDE.md), 값을 어디서 가져오는지는 [데이터 소스](docs/providers.md)에 있습니다.
설치 파일을 만드는 방법은 [직접 빌드하기](docs/install.md#직접-빌드하기)를 보세요.
