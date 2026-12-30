# 설치

위젯을 설치하고 보려는 도구를 연결하면 끝입니다. 터미널은 쓰지 않아도 됩니다.

## 준비물

| | 필요한 것 |
|---|---|
| Windows | 64비트(x64) Windows 10 또는 11 |
| macOS | Apple Silicon(M1 이후) Mac. Intel Mac용 설치 파일은 만들지 않습니다 |
| 계정 | Claude, ChatGPT, Google 가운데 보려는 것의 구독 계정 |

## 1. 설치 파일 받기

1. [**다운로드 페이지**](https://github.com/brightdragom/ai-usage-widget/releases/latest)를 엽니다. 이 저장소를 볼 수 있는 GitHub 계정으로 로그인해야 하며, 로그인하지 않으면 404 오류가 나옵니다.
2. **Windows용 받기**나 **Mac용 받기**를 누르면 바로 받습니다. 받은 파일의 이름은 다음과 같습니다.
   - Windows: `AI-Usage-Widget-Windows.exe`
   - macOS: `AI-Usage-Widget-macOS.dmg`

이 주소에는 항상 최신 버전이 있습니다.

## 2. 위젯 설치

설치 파일에 아직 서명이 없어 운영체제가 경고합니다. 위의 방법으로 직접 받은 파일일 때만 계속하세요.

### Windows

1. 설치 파일을 실행합니다. **Windows의 PC 보호** 창이 뜨면 **추가 정보** → **실행**을 누릅니다.
2. 안내를 따라 설치합니다. 관리자 권한은 필요 없고, 기본 위치는 `%LOCALAPPDATA%\AI Usage Widget`입니다. 화면을 그리는 데 필요한 WebView2가 없으면 설치 중에 내려받습니다.
3. 시작 메뉴에서 **AI Usage Widget**을 엽니다.

### macOS

1. DMG를 열고 **AI Usage Widget**을 **응용 프로그램** 폴더로 끌어 놓습니다.
2. 앱을 엽니다. 개발자를 확인할 수 없다는 경고가 뜨면 창을 닫습니다.
3. **시스템 설정 → 개인정보 보호 및 보안**에서 아래로 내려 **그래도 열기**를 누르고 한 번 더 확인합니다. ([Apple 안내](https://support.apple.com/ko-kr/102445))

Dock에는 나타나지 않습니다. 화면 위쪽 메뉴 막대에서 아이콘을 찾으세요.

## 3. 도구 연결

처음 켜면 위젯에 도구마다 버튼이 하나씩 있습니다. 쓰는 것만 누르세요. 하나를 연결하고 나면 나머지는 위젯에서 사라지고, 설정의 **도구**에서 언제든 연결할 수 있습니다.

| 버튼 | 누르면 |
|---|---|
| **설치하고 로그인** | 도구를 만든 회사의 공식 설치 프로그램을 내려받아 설치하고, 이어서 로그인 화면을 엽니다. 수백 MB라 몇 분 걸릴 수 있습니다 |
| **로그인** | 브라우저에서 로그인 화면을 엽니다. 평소 쓰는 계정으로 로그인하면 됩니다 |
| 버튼 없이 **연결됨** | 이미 쓸 수 있습니다. 할 일이 없습니다 |

로그인은 각 회사의 화면에서 합니다. 위젯은 비밀번호나 로그인 정보를 받지 않습니다. 로그인을 마치면 잠시 뒤 사용률이 나타납니다. 이제 [사용 설명서](usage.md)를 보세요.

### 무엇이 설치되고 무엇이 보이나

구독 사용량을 다른 앱에 알려주는 공식 프로그램이 필요해서 도구마다 하나씩 설치합니다. 직접 실행할 일은 없습니다.
Claude나 ChatGPT의 데스크톱 앱 안에서 같은 프로그램을 찾으면 그것을 쓰고 따로 설치하지 않습니다. 이때는 **로그인** 버튼이 나옵니다.

데스크톱 앱이 있는데도 **설치하고 로그인**이 나올 수 있습니다. 그대로 눌러도 되고, 쓰던 앱에는 영향이 없습니다.

- Claude 앱은 앱 안의 **Code** 탭을 쓸 때 이 프로그램을 내려받습니다. 채팅만 썼다면 아직 없을 수 있습니다.
- ChatGPT 앱은 컴퓨터에 따라 다른 앱이 ChatGPT 앱 안의 프로그램을 실행하지 못하게 막습니다.
- Gemini 앱과 Antigravity 앱에는 사용량을 알려주는 프로그램이 들어 있지 않습니다.

| 도구 | 설치하는 것 | 보이는 한도 |
|---|---|---|
| Claude Code | Anthropic의 [Claude Code](https://code.claude.com/docs/en/setup) | Claude 웹, 데스크톱 앱, Claude Code가 [함께 쓰는 한도](https://support.claude.com/en/articles/11647753-understanding-usage-and-length-limits) |
| ChatGPT · Codex | OpenAI의 [Codex](https://github.com/openai/codex) | ChatGPT 플랜의 한도. Plus, Pro, Business는 [ChatGPT와 Codex가 함께 씁니다](https://help.openai.com/en/articles/20001625-understanding-chatgpt-and-codex-usage-limits). Instant 채팅은 포함되지 않습니다 |
| Antigravity(Gemini) | Google의 [Antigravity CLI](https://antigravity.google/docs/cli/install) | Antigravity의 한도. **Gemini 앱의 채팅은 포함되지 않습니다** |

- Codex 프로그램에는 **ChatGPT 계정**으로 로그인해야 합니다. API 키로 로그인하면 사용량이 나오지 않습니다.
- Gemini CLI는 2026-06-18에 개인 계정 지원이 끝나, 이 앱은 후속 도구인 Antigravity에서 값을 읽습니다.
- 설치 프로그램은 터미널에서도 쓸 수 있도록 사용자 `PATH`에 프로그램이 설치된 폴더를 추가합니다.

### 터미널에서 직접 설치하기

이미 터미널에서 쓰고 있다면 할 일이 없습니다. 버튼 대신 직접 하려면 아래 명령을 씁니다. 2026-12-28에 각 도구의 공식 문서에서 확인했습니다.

| 도구 | macOS | Windows (PowerShell) | 로그인 |
|---|---|---|---|
| Claude Code | `curl -fsSL https://claude.ai/install.sh \| bash` | `irm https://claude.ai/install.ps1 \| iex` | `claude auth login` |
| ChatGPT · Codex | `curl -fsSL https://chatgpt.com/codex/install.sh \| sh` | `irm https://chatgpt.com/codex/install.ps1 \| iex` | `codex login` |
| Antigravity(Gemini) 1.5.22 이상 | `curl -fsSL https://antigravity.google/cli/install.sh \| bash` | `irm https://antigravity.google/cli/install.ps1 \| iex` | `agy login` |

## 터미널로 설치하고 쓰기

설치 파일을 직접 여는 대신 명령으로 설치할 수 있습니다. 저장소가 비공개라서 [GitHub CLI](https://cli.github.com)가 필요합니다. 처음 한 번은 `gh auth login`으로 저장소를 볼 수 있는 계정에 로그인하세요.

### Windows (PowerShell)

```powershell
gh release download -R brightdragom/ai-usage-widget -p "*Windows.exe" -D $env:TEMP --clobber
& "$env:TEMP\AI-Usage-Widget-Windows.exe" /S /R
```

`/S`는 묻지 않고 설치하고, `/R`은 설치한 뒤 위젯을 켭니다. 새 버전으로 업데이트할 때도 같은 명령을 씁니다. 켜져 있던 위젯은 알아서 끄고 다시 켭니다.

| 할 일 | 명령 |
|---|---|
| 열기 | `& "$env:LOCALAPPDATA\AI Usage Widget\ai-usage-widget.exe"` |
| 종료 | `Stop-Process -Name ai-usage-widget` |
| 버전 확인 | `& "$env:LOCALAPPDATA\AI Usage Widget\usage-bridge.exe" --version` |
| 제거 | `& "$env:LOCALAPPDATA\AI Usage Widget\uninstall.exe" /S` |

### macOS (Apple Silicon)

```bash
gh release download -R brightdragom/ai-usage-widget -p "*macOS.dmg" -D /tmp --clobber
hdiutil attach -quiet -nobrowse /tmp/AI-Usage-Widget-macOS.dmg
ditto "/Volumes/AI Usage Widget/AI Usage Widget.app" "/Applications/AI Usage Widget.app"
hdiutil detach -quiet "/Volumes/AI Usage Widget"
open -a "AI Usage Widget"
```

새 버전으로 업데이트할 때는 위젯을 먼저 종료하고 같은 명령을 씁니다.

| 할 일 | 명령 |
|---|---|
| 열기 | `open -a "AI Usage Widget"` |
| 종료 | `pkill ai-usage-widget` |
| 버전 확인 | `"/Applications/AI Usage Widget.app/Contents/MacOS/usage-bridge" --version` |

제거하기 전에 할 일과 macOS에서 제거하는 방법은 [제거](#제거)에 있습니다. 도구에 로그인하는 명령은 [터미널에서 직접 설치하기](#터미널에서-직접-설치하기)에 있고, 터미널의 Claude Code가 응답할 때마다 값을 받으려면 [고급 설정](usage.md#고급-터미널에서-더-빠르게-갱신)을 켭니다.

## 업데이트

자동 업데이트는 아직 없습니다. 트레이(메뉴 막대) 아이콘에서 위젯을 **종료**하고 [다운로드 페이지](https://github.com/brightdragom/ai-usage-widget/releases/latest)에서 새 설치 파일을 받아 같은 방법으로 설치합니다. 설정과 이력은 그대로 남습니다. 설정 화면 오른쪽 위에서 바뀐 버전을 확인할 수 있습니다.

Windows에서 이전 버전을 제거할지 물으면 **Do not uninstall**(제거하지 않기)을 고릅니다. 제거하는 쪽을 골랐다면 **Delete the application data**는 체크하지 마세요. 설정과 이력까지 지워집니다.
0.2.0에서 업데이트하면서 제거하는 쪽을 고르면 **로그인할 때 자동으로 시작**이 꺼지므로 설정에서 다시 켜세요. 0.3.0부터는 어느 쪽을 골라도 유지됩니다.

## 제거

1. "Claude Code에 연결"을 눌렀다면 설정 맨 아래의 **고급**에서 먼저 **연결 해제**를 누릅니다. 그래야 원래 쓰던 statusline으로 돌아갑니다.
2. API 키를 등록했다면 **키 삭제**를, 텔레그램을 연결했다면 **텔레그램 연결 해제**를 누릅니다. 키와 토큰은 운영체제의 보안 저장소에 있어 앱을 지워도 남습니다.
3. **로그인할 때 자동으로 시작**을 끄고, 트레이(메뉴 막대) 아이콘에서 **종료**합니다.
4. Windows는 **설정 → 앱 → 설치된 앱**에서 제거하고, macOS는 응용 프로그램 폴더에서 앱을 휴지통으로 옮깁니다.
5. 설정과 이력까지 지우려면 아래 폴더를 삭제합니다.
   - Windows: `%LOCALAPPDATA%\dev.ai-usage-widget.desktop`
   - macOS: `~/Library/Application Support/dev.ai-usage-widget.desktop`

연결할 때 설치한 Claude Code, Codex, Antigravity는 위젯을 지워도 남습니다. 필요 없으면 각 도구의 문서를 보고 지우세요. ([Claude Code](https://code.claude.com/docs/en/setup#uninstall-claude-code))

## 직접 빌드하기

설치 파일은 만들려는 운영체제에서 빌드해야 합니다. Node 24 이상, [Rust](https://rustup.rs), [Tauri 준비물](https://v2.tauri.app/start/prerequisites/)(Windows는 C++ 빌드 도구, macOS는 Xcode 명령줄 도구)이 필요합니다.

```bash
git clone https://github.com/brightdragom/ai-usage-widget.git
cd ai-usage-widget
npm ci
npm run tauri build
```

결과는 `target/release/bundle/`의 `nsis/`(Windows)나 `dmg/`(macOS)에 생깁니다.
