# AI Usage Widget

Windows와 macOS 바탕화면에 띄우는 위젯. Claude Code와 Codex(ChatGPT 플랜)의
사용률, 남은 한도, 리셋 시각을 그래프로 보여준다. 키를 등록하면 OpenAI와 Claude API의 이번 달 지출도 보여준다.

- 무엇을 만드는가: @docs/product.md
- 어떤 순서로 만드는가: `docs/roadmap.md` (진행 상태의 유일한 기록)
- 데이터를 어디서 가져오는가: `docs/providers.md` (어댑터를 만지기 전에 반드시 읽는다)
- 사용자에게 어떻게 설명하는가: `README.md`, `docs/install.md`, `docs/usage.md` (화면 문구나 동작을 바꾸면 함께 고친다)

## 구조와 소유권

| 경로 | 내용 | 담당 에이전트 |
|---|---|---|
| `contracts/` | Rust와 UI가 공유하는 `UsageSnapshot` 스키마, 이력과 설정의 예시, Tauri 명령 목록 | 메인 세션만 수정 |
| `fixtures/` | 도구별 입력과 기대 출력 (골든 케이스) | provider-engineer |
| `crates/usage-core/` | 어댑터, 스케줄러, 이력, 예측, 알림 판단, 설정. Tauri 의존 금지 | provider-engineer |
| `crates/usage-bridge/` | statusline 입력을 스냅샷 파일로 저장하는 소형 CLI | provider-engineer |
| `src/` | React + TypeScript 위젯 UI | widget-engineer |
| `src-tauri/`, `.github/` | 창, 트레이, 자동 시작, 패키징, CI | platform-engineer |

`usage-core`를 Tauri와 분리하는 이유: GUI가 없는 Linux 서버와 CI에서도 핵심 로직을 전부 테스트하기 위해서다.

## 어기면 안 되는 규칙

1. **남의 자격증명을 읽지 않는다.** Claude, Codex, Google의 토큰 파일, 키체인 항목, 브라우저 쿠키를 읽거나
   비공개 엔드포인트를 직접 호출하지 않는다. 공식 CLI가 스스로 내놓는 출력과, 사용자가 이 앱에 직접 입력한 키로 부르는
   공식 API만 쓴다. 사용자 계정이 정지될 수 있고, Anthropic과 Google 약관이 금지한다. 근거는 `docs/providers.md`에 있다.
   입력받은 키는 OS 보안 저장소에만 둔다.
2. **모르는 값은 0이 아니라 `null`이다.** 0%로 표시하면 사용자는 한도가 남았다고 믿는다.
3. **측정 시각(`observedAt`)을 항상 함께 보여준다.** 소스마다 갱신 주기가 달라 화면의 숫자가 과거 값일 수 있다.
4. **사용자의 기존 설정을 덮어쓰지 않는다.** `statusLine` 등은 동의를 받고, 백업하고, 기존 명령을 이어서 실행한다.
5. **이메일, 계정 ID, 작업 경로, 세션 ID는 저장하지도 로그에 남기지도 않는다.** 픽스처에도 넣지 않는다.
   예외는 텔레그램으로 알릴 대화 번호 하나다. 봇의 토큰과 함께 OS 보안 저장소에만 둔다.
6. **사용량을 밖으로 보내지 않는다.** 예외는 사용자가 켠 휴대폰 알림뿐이다 (`phone/`). 텔레그램(사용자가 만든 봇)에는 초기화된 도구의
   이름을 보내고, 사용률은 연결한 대화에서 물었을 때만 답한다. ntfy는 채널 이름을 아는 누구나 볼 수 있어 도구 이름도 사용률도 넣지 않는다.

## 검증

```
node scripts/check.cjs          # 전체: 계약, 픽스처, 정책, 타입, 린트, 테스트
node scripts/check.cjs --fast   # 계약, 픽스처, 정책, 타입만 (턴이 끝날 때 훅이 자동 실행)
node scripts/check.cjs --strict # 도구가 없어 건너뛴 항목도 실패로 처리 (CI용)

scripts/linux-shell/run.sh check          # Linux 서버: 컨테이너에서 src-tauri까지 전체 검증
scripts/linux-shell/run.sh smoke 폴더     # Linux 서버: 앱을 가상 화면에서 끝까지 돌려 보고 스크린샷
```

- GitHub의 시험(`ci.yml`)은 PR을 올리거나 병합해도 돌지 않는다. 새 버전을 내보낼 때만 손으로 실행한다. 공개 저장소라 비용은 들지 않는다.
  그래서 PR을 올리기 전에 전체 검사를 직접 돌리고, Windows에서 확인하지 못한 변경이면 PR에 그렇게 적는다.
- `SKIP`은 통과가 아니다. 완료를 보고할 때 건너뛴 항목을 그대로 밝힌다.
- 창 투명도, 항상 위, 트레이, 자동 시작은 Linux에서 확인할 수 없다. Windows나 macOS 실기기에서 본 것만 "확인함"이라고 쓴다.

## 개발 환경

- Node 24 이상과 Rust가 필요하다. Rust 버전은 `rust-toolchain.toml`을 따른다.
- 시스템 도구가 오래된 기기에서는 `.toolchain/bin/`(git 제외)에 새 도구의 링크를 둔다. `check.cjs`와 `run.sh`는 이 폴더를 먼저 찾는다.
  셸에서 직접 쓸 때는 `export PATH="$PWD/.toolchain/bin:$PATH"`를 먼저 실행한다.
- 메모리가 적은 공용 서버에서는 `CARGO_BUILD_JOBS=2`로 빌드한다.
- `npm run dev`는 Tauri 없이 브라우저에서 모든 픽스처를 세 크기로 보여주는 갤러리를 연다. 어두운 테마는 `?theme=dark`, 설정 화면은 `#settings`.

## 작업 방식

- 마일스톤 단위 작업은 `/build-milestone M1`처럼 시작한다. 한 영역의 작은 수정은 에이전트 없이 바로 한다.
- 새 설치 파일을 사용자에게 줄 때마다 `Cargo.toml`의 버전을 올린다(버전은 여기에만 둔다). 사용자는 설정 화면의 버전으로 새로 설치됐는지 확인한다. 올리는 순서는 `desktop-shell` 스킬의 "새 버전 내보내기"에 있다.
- 계약을 바꿀 때는 스키마, 예시, 픽스처, Rust 타입, TS 타입을 같은 변경에 담는다.
- 도구의 출력 형식은 자주 바뀐다. 기억에 의존하지 말고 공식 문서나 실제 출력으로 확인한 뒤 `docs/providers.md`의 확인 날짜를 갱신한다.
