# AI Usage Widget

Claude Code, ChatGPT와 Codex의 **사용률, 남은 한도, 리셋 시각**을 바탕화면에서 한눈에 보는 위젯입니다.
Windows와 macOS에서 동작합니다.

![작게, 보통, 크게 세 가지 크기의 위젯](docs/images/widget-sizes.png)

*예시 데이터로 찍은 화면입니다.*

- 지금 얼마나 썼고 얼마나 남았는지, 언제 리셋되는지 봅니다.
- 추이 그래프로 이 속도면 리셋 전에 바닥날지 미리 압니다.
- 80%, 95%를 넘으면 알려줍니다. 비율은 바꿀 수 있습니다.
- 초기화 전에 한도가 바닥날 것 같거나 한동안 사용량을 읽지 못하면 알려줍니다.
- 많이 쓴 한도가 초기화되거나, 7일 한도가 많이 남은 채 초기화가 하루 앞으로 다가오면 알려줍니다. 초기화 알림은 [텔레그램이나 ntfy로 휴대폰에서도](docs/usage.md#휴대폰으로-알림-받기) 받을 수 있습니다.
- 텔레그램에는 초기화된 도구와 한도의 이름이 나옵니다. 봇에게 `/usage`를 보내면 지금 사용량을, `/refresh`를 보내면 새로 조회해서 답합니다.
- 세로나 가로로 놓고, 도구의 순서를 바꾸고, 그래프는 도구마다 접을 수 있습니다.
- 항상 다른 창 위에 띄우거나, 최소화해 두고 트레이(메뉴 막대) 아이콘에 마우스를 올릴 때만 볼 수 있습니다.

## 무엇을 보여주나

| 도구 | 보여주는 것 | 필요한 것 |
|---|---|---|
| Claude Code | 5시간, 7일, 모델별 한도와 추가 사용 금액 | Claude 구독 계정 |
| ChatGPT · Codex | 기간별 한도와 크레딧 잔액 | ChatGPT 계정 |
| OpenAI API, Claude API (선택) | 이번 달 지출과 월 예산 대비 비율 | 조직의 Admin 키 |

Claude는 웹과 데스크톱 앱에서 쓴 것까지, ChatGPT는 Codex와 함께 쓰는 것까지 [한 한도](docs/install.md#무엇이-설치되고-무엇이-보이나)로 보여줍니다.

## 시작하기

### 설치 파일로 설치하기

1. [**다운로드 페이지**](https://github.com/brightdragom/ai-usage-alarm-widget/releases/latest)에서 설치 파일을 받아 [설치합니다](docs/install.md).
2. 위젯을 엽니다. 이미 쓰고 있는 도구는 스스로 찾아 표시합니다.
3. 처음이면 위젯에서 도구 옆의 **로그인**이나 **설치하고 로그인**을 누릅니다. 터미널은 쓰지 않아도 됩니다.

### 터미널로 설치하기

터미널이 편하면 명령으로 설치하고 업데이트할 수 있습니다. 언제나 최신 버전을 받습니다.

Windows (PowerShell)

```powershell
$url = (irm https://api.github.com/repos/brightdragom/ai-usage-alarm-widget/releases/latest).assets.browser_download_url -like "*Windows.exe"
irm "$url" -OutFile "$env:TEMP\AI-Usage-Widget.exe"
& "$env:TEMP\AI-Usage-Widget.exe" /S /R
```

macOS (Apple Silicon)

```bash
url=$(curl -fsSL https://api.github.com/repos/brightdragom/ai-usage-alarm-widget/releases/latest | grep -o '"browser_download_url": *"[^"]*macOS.dmg"' | cut -d '"' -f 4)
curl -fsSL "$url" -o /tmp/AI-Usage-Widget.dmg
hdiutil attach -quiet -nobrowse /tmp/AI-Usage-Widget.dmg
ditto "/Volumes/AI Usage Widget/AI Usage Widget.app" "/Applications/AI Usage Widget.app"
hdiutil detach -quiet "/Volumes/AI Usage Widget"
open -a "AI Usage Widget"
```

잠시 뒤 위젯이 나타납니다. 이미 쓰고 있는 Claude Code와 Codex는 스스로 찾습니다. 로그인하지 않은 도구는 `claude auth login`, `codex login`으로 로그인하면 됩니다.
업데이트, 종료, 제거 명령은 [터미널로 설치하고 쓰기](docs/install.md#터미널로-설치하고-쓰기)에 있습니다.

### 더 알아보기

자세한 내용은 문서에 있습니다.

- **[설치](docs/install.md)**: 보안 경고, 도구 연결, 터미널 명령, 업데이트, 제거
- **[사용 설명서](docs/usage.md)**: 화면 읽는 법, 설정, API 지출, 문제 해결

## 개인정보와 안전

- 다른 도구의 로그인 정보나 토큰을 읽지 않습니다. 공식 CLI에 사용량을 물어보고 그 답만 씁니다.
- 사용량 이력은 내 컴퓨터에만 저장합니다. 이메일, 계정 ID, 작업 경로는 저장하지 않습니다. 텔레그램을 연결하면 내 대화 번호를 아래의 보안 저장소에 둡니다.
- 텔레그램 알림을 켜면 텔레그램 서버로 초기화된 도구와 한도의 이름을 보냅니다. 사용률과 지출은 연결한 대화에서 물었을 때만 보냅니다. ntfy는 채널 이름을 아는 누구나 볼 수 있어 도구 이름과 사용량을 보내지 않습니다.
- 직접 입력한 API 키와 텔레그램 봇의 토큰은 macOS 키체인이나 Windows 자격 증명 관리자에만 저장합니다.
- 모르는 값은 0%가 아니라 `—`로 표시하고, 언제 측정한 값인지 함께 보여줍니다.

## 어디까지 확인했나

버전 0.5.5이고 아직 정식 배포 전입니다. 2026-12-31 기준입니다. 아래에 적은 GitHub의 자동 시험은 0.5.3에서 마지막으로 돌렸습니다.

| | 상태 |
|---|---|
| Windows | GitHub의 Windows Server 2025에서 설치, 이전 버전에서 업데이트, 표시, 이동, 가로 배치, 최소화와 트레이 미리 보기, 설정, 알림, 도구 설치와 로그인 창 열기, 제거를 자동으로 시험합니다. 개인 PC 한 대에서 설치, 도구 자동 찾기, Claude 로그인, 사용량 표시를 확인했습니다. 개인 PC에서 트레이와 알림, 재부팅 후 자동 시작은 아직 확인하지 못했습니다 |
| macOS | GitHub의 Apple Silicon Mac에서 터미널로 설치, 위젯과 메뉴 막대 표시, 도구 찾기, 업데이트를 자동으로 시험합니다. 개인 Mac에서 설정, 로그인, 최소화, 알림은 아직 확인하지 못했습니다 |
| Claude Code | 실제 계정의 `/usage` 화면과 값이 일치하는 것을 확인했습니다 |
| ChatGPT · Codex | 개인 PC에서 실제 계정의 ChatGPT 사용량 화면과 비교했습니다. 한도의 종류와 리셋 시각이 같고, 사용률은 사용 중에 몇 분 간격으로 읽어 4~5%포인트 차이가 났습니다 |
| 휴대폰 알림 (ntfy) | 초기화 시각에 맞춰 예약하는 것은 Windows에서 시험용 서버로 확인했습니다. 예약한 시각에 알림이 나오는 것은 실제 ntfy.sh에서 확인했습니다. 실제 휴대폰으로는 아직 받아 보지 못했습니다 |
| 휴대폰 알림 (텔레그램) | 연결, 초기화 알림, 해제는 Windows에서 시험용 서버로 확인했습니다. 시험 알림이 오는 것은 실제 봇과 휴대폰으로 확인했습니다. `/usage`에 답하는 것은 실제 봇으로 0.5.5를 써 본 사용자가 확인했습니다. 도구 이름이 나오는 초기화 알림은 실제로 아직 받아 보지 못했습니다. macOS에서 연결하는 것은 따로 확인하지 못했습니다 |
| API 지출 | 공식 문서와 예시 응답으로 만들었습니다. 로그인한 실제 계정으로는 아직 확인하지 못했습니다 |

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
