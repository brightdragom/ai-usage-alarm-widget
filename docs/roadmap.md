# 로드맵

완료 조건을 모두 확인한 항목만 체크한다. 확인하지 못한 조건은 이유를 항목 아래에 적는다.

## M0. 프로젝트 뼈대
- [x] Cargo 워크스페이스(`crates/usage-core`, `crates/usage-bridge`, `src-tauri`)와 Vite + React + TS 구성
- [x] CI: ubuntu, macos, windows에서 `node scripts/check.cjs --strict`와 Tauri 빌드
  - 2026-12-28: 첫 실행에서 세 OS 모두 엄격 검사 10개를 통과했고, macOS(Apple Silicon) DMG와 Windows(x64) 설치 파일이 만들어졌다.
- 완료 조건: 세 OS의 CI가 통과하고, Windows나 macOS에서 빈 창이 뜬다.
  - 2026-12-28: Ubuntu 24.04 컨테이너에서 엄격 모드 검증을 통과했고 창이 뜨는 것을 확인했다. Windows는 GitHub의 Windows Server 2025에서 확인했고, macOS는 아직 확인하지 못했다.

## M1. 데이터가 실제로 들어오는지 확인
- [x] 먼저 확인: Claude 데스크톱 앱 세션에서 `statusLine`이 실행되는가
  - 실행되지 않는다. 대신 `claude -p /usage`가 구조화된 값을 주므로 이것을 기본 소스로 삼고 statusline은 보조로 내렸다.
- [ ] 먼저 확인: `agy usage --json`의 실제 구조. 개인정보를 지운 출력을 픽스처로 추가
  - 로그아웃 출력만 확인했다. 로그인한 출력은 Google 계정이 있어야 얻을 수 있다.
- [x] `usage-bridge`: stdin 수신, 필요한 필드만 원자적으로 저장, 기존 statusline 명령 이어서 실행
- [x] Claude Code, Codex, Antigravity 어댑터
- 완료 조건: 모든 픽스처가 Rust 골든 테스트를 통과하고, 실제 계정의 값이 각 도구의 `/usage` 또는 `/status` 화면과 일치한다.
  - 2026-12-28: 골든 테스트 통과. Claude Code는 실제 계정의 `/usage` 화면과 일치했다. Codex와 Antigravity는 로그인한 계정이 없어 대조하지 못했다.

## M2. 위젯 (첫 사용 가능 버전)
- [ ] 플로팅 창: 소형과 중형, 드래그 이동, 위치 기억, 항상 위 전환
  - 구현함. Windows Server 2025에서 드래그와 위치 복원, 항상 위 속성을 확인했다. macOS와 여러 모니터는 실기기 확인이 남았다.
- [ ] 트레이 / 메뉴 막대 요약
  - 구현함. 메뉴 문구만 테스트했고 실제 트레이는 실기기 확인이 남았다.
- [x] SQLite 이력과 추이 그래프
- [x] 도구 연결 화면: 설치 여부 감지, statusline 연결과 해제, 백업
  - Antigravity statusline은 `usage-bridge antigravity`를 직접 연결해야 한다. 설정 파일 형식을 실제로 확인한 뒤 버튼을 만든다.
- [ ] 터미널 없이 연결: 데스크톱 앱에 든 CLI 찾기, 공식 설치 프로그램 실행, 브라우저 로그인
  - 구현함. 2026-12-28에 첫 실기기(개인 Windows PC)에서 Claude, ChatGPT, Gemini를 설치했는데도 도구를 하나도 찾지 못해 추가했다. 그 PC의 정확한 원인은 아직 모른다.
    Linux에서 실제 설치 프로그램 세 개로 설치와 인식을 확인했다. 데스크톱 앱에 든 CLI와 실제 로그인은 실기기 확인이 남았다.
- 완료 조건: 두 OS 실기기에서 `desktop-shell` 스킬의 체크리스트를 통과한다.
  - 아직 통과하지 않았다. 2026-12-28에 Linux 가상 화면에서 `run.sh smoke`로 표시, 크기 맞춤, 위치 저장과 복원, 중복 실행, 설정 창, 숨기기를 확인했다.
    설정 창에서 statusline을 연결하면 보낸 값이 위젯에 반영되고, 해제하면 원래 명령으로 돌아오는 것도 같은 테스트로 확인했다. 트레이, 투명도, 드래그, 항상 위는 실기기에서만 확인할 수 있다.
  - 2026-12-28: 첫 설치 파일을 Windows Server 2025에서 `windows-smoke.ps1`로 돌려 19개 중 16개를 통과했다. 실패한 세 가지(포커스를 뺏음, 투명 창 모서리의 흰 사각형,
    기본 설치 폴더에서 statusline 연결 불가)와 Git Bash 대신 WSL의 `bash`를 실행하는 문제를 고쳤다. 고친 설치 파일은 19개를 모두 통과했다.

## M3. 예측과 알림
- [x] 소진 예측: 최근 속도로 리셋 전에 바닥나는지 표시
- [x] 임계값 알림(기본 80%, 95%), 한 리셋 주기에 한 번만
- [x] 대형 위젯, 테마
- [ ] 자동 시작
  - 구현함. Windows에서 레지스트리 등록과 해제를 확인했다. 재부팅 후 동작은 실기기 확인이 남았다.
- 완료 조건: 시계를 주입한 테스트로 예측과 알림 중복 방지를 검증한다.
  - 2026-12-28: `forecast.rs`, `alerts.rs`의 테스트로 통과. 알림이 실제로 화면에 뜨는지와 자동 시작은 실기기 체크리스트에 있다.

## M4. API 종량제 (선택)
- [ ] OpenAI, Claude Admin API 지출액과 월 예산 대비 표시
  - 구현함. 실제 Admin 키가 없어 금액을 대조하지 못했고, macOS 키체인에 저장되는지는 실기기 확인이 남았다. Windows 자격 증명 관리자에 저장되고 지워지는 것은 확인했다.
- 완료 조건: 키가 로그, 설정 파일, 이력 어디에도 평문으로 남지 않는다.
  - 2026-12-28: 조회, 예산 변경, 키 교체, 삭제를 거친 뒤 데이터 폴더의 파일에 키가 없음을 `monitor.rs`의 테스트로 확인했다.

## M5. 배포와 OS 고유 위젯 (선택)
- [ ] 앱 식별자(`dev.ai-usage-widget.desktop`)와 이름 확정. 배포 후에 바꾸면 사용자 설정과 이력이 끊긴다
- [ ] macOS 서명과 공증(지금은 임시 서명), Windows 서명, 자동 업데이트
- [ ] Claude Code를 대신 설치하는 기능이 Anthropic 상용 약관의 대상인지 확인 (`docs/providers.md`)
- [x] macOS WidgetKit, Windows 위젯 보드 타당성 조사: `docs/native-widgets.md`
- 완료 조건: 깨끗한 기기에서 보안 경고 없이 설치된다.
