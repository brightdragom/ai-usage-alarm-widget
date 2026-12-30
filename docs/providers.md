# 데이터 소스

최종 확인: 2026-12-28. 형식이 바뀌기 쉬우니 어댑터를 수정하기 전에 링크를 다시 확인한다.

## 요약

| 도구 | 소스 | 방식 | 얻는 값 | 상태 |
|---|---|---|---|---|
| Claude Code | `claude -p /usage`의 `usage_report` | 폴링 | 5시간, 7일, 모델별 사용률, 리셋, 추가 사용 크레딧 | **실제 값으로 확인** |
| Claude Code | `statusLine` stdin의 `rate_limits` | 푸시, 보조 | 5시간, 7일 사용률과 리셋 | 문서로 확인. 데스크톱 앱에서는 실행되지 않음 |
| Codex (ChatGPT 플랜) | `codex app-server`의 `account/rateLimits/read` | 폴링 | 기간별 사용률, 리셋, 크레딧 잔액 | 로그아웃 응답은 실제로, 나머지는 스키마로 확인 |
| Antigravity (Gemini) | `agy usage --json` | 폴링 | 모델군별 남은 비율, 리셋 | 실제 출력으로 구조 확인. 주간 한도 하나만 나온 계정이고, 다 쓴 상태의 사용률과 리셋 시각은 명령의 글자 출력과 일치. 리셋된 뒤의 값은 아직 못 봄 |
| Antigravity (Gemini) | `statusLine` stdin의 `quota` | 푸시, 보조 | 위와 같음 | 문서로 확인 |
| OpenAI API | `GET /v1/organization/costs` (Admin 키) | 폴링 | 이번 달 지출액. 잔액은 없음 | 문서로 확인. 실제 서버의 키 거절(401)까지 확인 |
| Claude API | `GET /v1/organizations/analytics/cost` (Admin 키, 베타) | 폴링 | 이번 달 지출액. 잔액은 없음 | 문서로 확인. 실제 서버의 키 거절(401)까지 확인 |
| Gemini 앱 채팅, ChatGPT Instant 채팅 | 없음 | - | - | 지원하지 않음 |

## 프로그램 찾기, 설치, 로그인

사용자가 터미널을 쓰지 않아도 되도록 앱이 `locate.rs`로 찾고 `connect.rs`로 설치와 로그인을 시작한다.

**한도의 범위** (2026-12-28 공식 문서 확인)
- Claude: [claude.ai, Claude Code, Claude Desktop의 사용량이 같은 한도에 들어간다](https://support.claude.com/en/articles/11647753-understanding-usage-and-length-limits). CLI 값이 데스크톱 앱 사용량까지 포함한다.
- ChatGPT: [12월부터 Plus, Pro, Business는 ChatGPT와 Codex가 사용량을 같이 쓴다](https://help.openai.com/en/articles/20001625-understanding-chatgpt-and-codex-usage-limits). Instant 텍스트 채팅은 빠진다.
  2026-12-28에 Plus 계정의 사용량 화면(설정 → 사용량)에서 "ChatGPT와 Codex 전체에서 함께 사용"이라는 안내를 확인했다. 위젯의 Codex 값과 한도의 종류, 리셋 시각이 같았다.
  사용률은 사용 중에 몇 분 간격으로 읽어 화면이 더 컸고, 화면의 값도 계속 늘고 있었다. **같은 시각에 읽은 값으로는 아직 비교하지 못했다.**
- Gemini 앱 채팅이 Antigravity 한도에 들어간다는 근거는 찾지 못했다.

**찾는 순서**: 사용자가 지정한 경로 → `PATH` → 공식 설치 폴더 → 데스크톱 앱이 사용자 폴더에 둔 CLI → 스토어 앱 폴더의 CLI

데스크톱 앱 안의 위치는 공식 문서에 없고 사용자들의 이슈에서 모았다. 앱이 바뀌면 못 찾을 수 있고, 그때는 설치 버튼이 나온다. (2026-12-28 다시 확인)

| 앱 | 위치 | 근거 |
|---|---|---|
| Claude (Windows, 3.1623.0부터) | `%LOCALAPPDATA%\Claude-Data\claude_<id>\claude-code\<버전>\<해시>\claude.exe` | [#103860](https://github.com/anthropics/claude-code/issues/103860), [#105310](https://github.com/anthropics/claude-code/issues/105310) |
| Claude (Windows, 그 전) | `%APPDATA%\Claude\claude-code\<버전>\[<해시>\]claude.exe`. MSIX 설치는 `%LOCALAPPDATA%\Packages\Claude_*\LocalCache\Roaming` 아래 | [#62690](https://github.com/anthropics/claude-code/issues/62690) |
| Claude (macOS) | `~/Library/Application Support/Claude/claude-code/<버전>/[<해시>/]claude.app/Contents/MacOS/claude` | [#120934](https://github.com/anthropics/claude-code/issues/120934) |
| ChatGPT, Codex (Windows) | `%LOCALAPPDATA%\OpenAI\Codex\bin\[<해시>\]codex.exe`. 앱이 복사해 둔 경우에만 있다 | [#31776](https://github.com/openai/codex/issues/31776), [#40700](https://github.com/openai/codex/issues/40700) |
| ChatGPT (Windows 스토어) | `C:\Program Files\WindowsApps\OpenAI.Codex_<버전>_x64__2p2nqsd0c76g0\app\resources\codex.exe` | [agent-review-bridge #28](https://github.com/tolgaertunc/agent-review-bridge/issues/28), [#71228](https://github.com/openai/codex/issues/71228) |
| ChatGPT, Codex (macOS) | `/Applications/{ChatGPT,Codex}.app/Contents/Resources/` 아래 `codex`, `codex-cli/bin/codex` | [#34083](https://github.com/openai/codex/issues/34083), [#67681](https://github.com/openai/codex/issues/67681) |

- Claude 앱은 Code 기능을 쓸 때 CLI를 내려받는다([#104672](https://github.com/anthropics/claude-code/issues/104672)). 앱만 설치한 상태에서도 있는지는 확인하지 못했다.
- `WindowsApps`는 목록을 볼 수 없어 `PackageManager`로 위치를 묻는다. 안의 프로그램을 실행하면 되는 PC와 "Access is denied"가 나는 PC가 있어([#31776](https://github.com/openai/codex/issues/31776)) `--version`이 성공할 때만 쓴다.
- Antigravity 데스크톱 앱에 `agy`가 들어 있다는 근거는 찾지 못했다. Gemini 앱에도 없다. 항상 설치해야 한다.

Codex는 [앱과 CLI가 같은 `.codex` 폴더를 쓰므로](https://developers.openai.com/codex/app/windows) 앱의 로그인을 이어 쓸 수 있다. Antigravity도 [한 번 로그인하면 앱과 CLI가 함께 쓴다](https://antigravity.google/docs/cli/install).
Claude 데스크톱 앱의 로그인은 CLI와 이어진다는 문서가 없어 따로 로그인해야 할 수 있다.

2026-12-28에 데스크톱 앱을 쓰는 개인 Windows PC 한 대에서 확인했다: Codex는 로그인 없이 바로 값이 나왔고, Claude는 **로그인** 버튼이 나와 한 번 로그인한 뒤 값이 나왔다.
위 표의 어느 위치에서 찾았는지는 보지 못했다. Antigravity는 아직 확인하지 못했다.

**설치와 로그인** (2026-12-28 확인)
- 설치 스크립트의 주소는 `connect.rs`의 `installer`에만 둔다. 세 도구를 실제로 설치해 앱이 바로 찾는 것을 확인했다 (Linux와 macOS는 임시 `HOME`, Windows Server 2025는 화면의 버튼으로). CI가 매번 다시 확인한다.
- 로그인 명령은 `claude auth login`, `codex login`, `agy login`이다. 셋 다 터미널 없이 실행해도 브라우저를 열고 기다린다. 화면이 없으면 `agy`는 코드 입력으로 바뀐다.
- 로그인 명령의 출력에는 로그인 주소가 있다. 읽거나 남기지 않는다.
- [Anthropic 정책](https://code.claude.com/docs/en/legal-and-compliance)은 최종 사용자가 수정하지 않은 Claude Code에 자기 구독으로 로그인하는 것을 허용한다. 다만 제품에 Claude Code를 미리 설치하거나 실행하려면
  상용 약관에 동의하고 조건을 지켜야 한다고 적혀 있다. 이 앱이 여기에 해당하는지는 **널리 배포하기 전에 Anthropic에 확인한다**. 이름과 로고를 우리 것처럼 쓰지 않는다.

## Claude Code

### CLI 조회 (기본)

문서: https://code.claude.com/docs/en/agent-sdk/typescript 의 `SDKUsageReport` (실험적이라 바뀔 수 있다고 적혀 있다)

1. `claude auth status --json`: `loggedIn`, `authMethod`, `subscriptionType`만 읽는다. 이메일과 조직이 함께 나오므로 나머지는 버린다.
   로그아웃 상태면 종료 코드가 1이지만 JSON은 나온다.
2. `claude -p /usage --output-format stream-json --verbose --no-session-persistence --safe-mode --strict-mcp-config`:
   assistant 메시지의 `usage_report.rate_limits`를 읽는다. `--output-format json`에는 이 필드가 없다.

2026-12-28에 v2.1.358로 확인한 것:
- 비용 0, 모델 호출 0회. 약 1초, 최대 메모리 약 150MB. 세션 기록이 남지 않는다.
- `limits[].kind`는 `session`(5시간), `weekly_all`(7일), `weekly_scoped`(모델이나 기능별 7일). 앞의 둘은 statusline과 같은 ID(`five_hour`, `seven_day`)로 저장해 이력을 잇는다.
- `rate_limits`가 `null`이면 Claude Code가 값을 받아오지 못한 것이다. API 키로 인증하면 `usage_report`가 아예 없다.
- `extra_usage` 금액은 통화의 최소 단위다. 달러가 아니면 자릿수를 알 수 없어 표시하지 않는다.
- `ANTHROPIC_API_KEY`가 있으면 구독 대신 키가 쓰이므로 자식 프로세스에서 뺀다.

Windows의 `WindowsApps\Claude.exe`는 데스크톱 앱을 여는 별칭이므로 CLI로 쓰지 않는다 ([공식 문서](https://code.claude.com/docs/en/troubleshoot-install)).

### statusline (보조)

문서: https://code.claude.com/docs/en/statusline

- 터미널에서 Claude Code를 쓰는 동안 응답 직후의 값을 받는다. 폴링 사이의 간격을 메우는 용도이며 연결하지 않아도 된다.
- **데스크톱 앱 방식(`--input-format stream-json`)에서는 실행되지 않는다.** 2026-12-28에 v2.1.358로 응답을 한 번 받고 1초 갱신을 켠 상태로 확인했다.
- `rate_limits.{five_hour,seven_day}.used_percentage`는 0~100, `resets_at`은 유닉스 초. 세션의 첫 응답 이후에 나타나고 각 창은 따로 빠질 수 있다.
- `rate_limits.spend_limit`은 회사 게이트웨이 사용자에게만 있다. `used_percentage`가 100을 넘을 수 있고 달러 필드는 없을 수 있다.
- 입력에 측정 시각이 없다. 가만히 있던 세션은 옛 값을 다시 보내므로, 같은 기간 안에서는 더 큰 값을 최신으로 본다.
- `statusLine`은 설정 칸이 하나뿐이다. 설정 화면의 연결 버튼이 `usage-bridge claude-code --then '<원래 명령>'`으로 바꾸고, 해제하면 되돌린다. 바꾸기 전에 `settings.json.ai-usage-widget-N.bak`을 남긴다. Windows에서는 두 셸의 따옴표 문법이 달라 따옴표 없이 쓸 수 있는 경로만 연결한다. 기본 설치 폴더에는 공백이 있으므로 데이터 폴더에 `usage-bridge` 사본을 두고 연결하며, 앱을 시작할 때 새 버전으로 바꾸고 해제할 때 지운다. 기존 명령에 따옴표가 있으면 연결하지 않는다.
- Windows에서는 Git Bash가 있으면 Git Bash로, 없으면 PowerShell로 실행된다. 경로에는 `/`를 쓰고, `~`는 두 셸 모두 홈 폴더로 바꾼다 (2026-12-28 공식 문서 확인).
- 신뢰하지 않은 폴더에서는 실행되지 않는다.

금지: OAuth 토큰으로 사용량 엔드포인트를 직접 호출하는 방식. 많은 공개 도구가 쓰지만
[Anthropic 정책](https://code.claude.com/docs/en/legal-and-compliance)은 개발자가 Claude.ai 자격증명이나 세션 토큰을
수집, 저장, 중개하는 것을 금지한다.

## Codex (화면 이름: ChatGPT · Codex)

문서: https://github.com/openai/codex/tree/main/codex-rs/app-server

- `codex app-server`를 stdio로 실행하고 `initialize` 요청, `initialized` 알림, `account/rateLimits/read` 요청 순으로 JSONL을 보낸다.
- 응답 타입은 `GetAccountRateLimitsResponse`다. `rateLimitsByLimitId`가 있으면 이것을, 없으면 `rateLimits`를 쓴다.
- `primary`, `secondary`의 의미를 위치로 단정하지 않는다. `windowDurationMins`로 판단한다. 플랜에 따라 주간 창만 오기도 한다.
- `credits.balance`는 문자열이거나 `null`이다. `individualLimit.limit`은 `"unlimited"`일 수 있다.
- ChatGPT 로그인이 필요하다. 아니면 `-32600`과 "codex account authentication required to read rate limits"가 온다 (0.180.0에서 확인).
- 서버는 요청하지 않은 알림도 보낸다. 그 안에 컴퓨터 이름과 설치 ID가 있으므로 `id`가 맞는 응답만 읽고 로그에 남기지 않는다.
- 자격증명은 codex 프로세스가 직접 다룬다. 우리는 `auth.json`을 열지 않는다.

## Antigravity (구 Gemini CLI)

문서: https://antigravity.google/docs/cli/statusline/ , https://antigravity.google/docs/cli/commands/usage/

- **Gemini CLI는 2026-06-18에 개인 계정(무료, AI Pro, Ultra) 지원이 끝났다.**
  [공지](https://github.com/google-gemini/gemini-cli/discussions/28017). 그래서 "Gemini"는 `agy`를 뜻한다.
- statusline의 `quota`는 버킷 ID별 객체다. `remaining_fraction`(0~1) 또는 `remaining_amount`, `reset_time`(ISO 8601), `disabled`(선택).
- 같은 stdin에 `email`이 들어온다. 저장하기 전에 버린다.
- `agy usage --json`은 v1.5.22 이상이 필요하고, Gemini API 키 로그인에서는 쓸 수 없다. 공식 폴링 간격 안내가 없으니 5분보다 자주 부르지 않는다.
- 로그아웃 상태면 stdout은 비어 있고, stderr에 "Please sign in to view account usage"가 나오며 종료 코드는 1이다 (1.6.4에서 확인).
- 로그인한 계정 하나의 실제 출력을 확인했다 (2026-12-30, 1.6.6, macOS). 5초쯤 걸리고 stderr는 비어 있으며 종료 코드는 0이다.
  - 한도는 `command.data.groups[].buckets[]`에 있다. 이 계정은 "Gemini Models" 묶음의 `gemini-weekly` 하나뿐이었다. 5시간 한도와 다른 모델군이 항상 있다고 가정하지 않는다.
  - 한도를 다 쓰면 `remaining_fraction`이 빠지지 않고 정수 `0`으로 온다. `disabled`는 없었다.
  - 이메일과 플랜 이름은 없다. `conversation_id` 필드가 있지만 비어 있었다. 값이 있어도 읽거나 남기지 않는다.
  - 두 모델군, 5시간 한도, `disabled`는 CodexBar의 테스트 예시를 따른 것이고 실제 출력에서는 아직 보지 못했다.
- 리셋 시각만 뒤로 밀리고 남은 비율은 그대로였다는 사용자 신고가 여럿 있다 (2026-12-30에 확인. [예 1](https://discuss.ai.google.dev/t/bug-quota-reset-timer-jumped-to-7-days-without-resetting-usage-stuck-on-5-day-lockout/203159),
  [예 2](https://discuss.ai.google.dev/t/bug-weekly-limit-not-reset-after-official-quota-reset-and-refresh-timer-was-pushed-back/203635)). Google의 설명은 찾지 못했고 실제 출력으로 보지도 못했다.
  `reset_time`이 바뀐 것만으로 초기화됐다고 판단하지 않는다. 같은 계정을 네 시간에 걸쳐 조회했을 때는 바뀌지 않았다.
- 조회 중에 브라우저 로그인 창이 열릴 수 있다는 보고가 있다. 조회할 때는 stdin을 닫고 실행하며, 로그인은 사용자가 버튼을 눌렀을 때만 시작한다.

금지: OAuth 토큰으로 `cloudcode-pa` 계열 엔드포인트를 직접 호출하는 방식.
[Gemini CLI 약관 문서](https://github.com/google-gemini/gemini-cli/blob/main/docs/resources/tos-privacy.md)가 약관 위반이며
계정 정지 사유가 될 수 있다고 명시한다.

## API 종량제 (선택)

공통
- 사용자가 직접 발급해 이 앱에 입력한 Admin 키만 쓴다. 키는 OS 보안 저장소(macOS 키체인, Windows 자격 증명 관리자)에 앱 이름으로
  저장하고, 설정과 이력에는 등록 여부와 월 예산만 남긴다. Linux는 개발용이라 키를 저장하지 않고 앱이 켜져 있는 동안만 기억한다.
- Admin 키는 조직을 관리할 수 있는 강한 권한이다. 응답이 다른 주소로 넘겨도 따라가지 않는다.
- 공식 잔액 조회 API를 찾지 못했다. 사용자가 입력한 월 예산 대비 지출로 표시하고 "잔액"이라고 부르지 않는다.
- 달의 경계는 UTC다. 집계가 늦으므로 한 시간에 한 번만 조회한다.
- 예산이나 키가 바뀌면 전에 계산한 비율과 이을 수 없어 그 API의 이력을 지우고 다시 시작한다.

OpenAI: [Costs 레퍼런스](https://developers.openai.com/api/reference/resources/organization/subresources/audit_logs/methods/get_costs)
- `start_time`(유닉스 초)부터 하루 단위로 준다. `limit` 기본값이 7이라 한 달을 읽으려면 31로 늘린다. 이어지는 쪽은 `next_page`를 `page`로 넘긴다.
- `amount.value`는 달러 단위 숫자다. 집계가 얼마나 늦는지 문서에 없어 `observedAt`은 조회한 시각이다.

Claude: [Usage and Cost Analytics API](https://platform.claude.com/docs/en/manage-claude/usage-cost-analytics-api)
- 베타라서 `anthropic-beta: analytics-usage-cost-2026-08-24` 헤더가 필요하다. 예전 `cost_report`는 레거시다.
- `cost.amount`는 **센트** 단위 문자열이다. 할인은 적용하고 크레딧은 빼기 전 금액이라 실제 청구액보다 클 수 있다.
- `data_refreshed_at`까지의 지출만 들어 있다. 보통 4시간, 길면 24시간 늦다. 이 시각을 `observedAt`으로 쓴다.
- `data_refreshed_at`이 `null`이면 0달러가 아니라 집계 전이다.
- 개인 Console 계정은 조직을 먼저 만들어야 Admin 키를 발급할 수 있다. claude.ai Team 플랜에서는 쓸 수 없다.
- 한 번에 최대 31일까지 조회할 수 있다.

## 참고 구현

[CodexBar](https://github.com/steipete/CodexBar)(MIT, macOS 전용)의 `docs/`에 도구별 예외 상황이 잘 정리되어 있다.
다만 Claude와 Codex에서 쓰는 OAuth 직접 호출은 가져오지 않는다.
