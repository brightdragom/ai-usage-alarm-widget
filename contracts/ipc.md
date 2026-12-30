# Tauri 명령과 이벤트

`src-tauri/`가 제공하고 `src/usage/tauri-source.ts`만 호출한다. 이름이나 페이로드를 바꿀 때는 이 문서와 양쪽 코드를 함께 고친다.
인자 이름은 JavaScript 쪽 표기다. 명령이 실패하면 사용자에게 보여줄 수 있는 문장을 문자열로 던진다.

## 명령

| 이름 | 인자 | 응답 |
|---|---|---|
| `get_snapshots` | 없음 | `UsageSnapshot[]`. 메모리에 있는 최신 값이라 바로 돌아온다. 아직 조회하지 못한 도구와 숨긴 도구는 빠진다 |
| `get_history` | `provider`, `spanSecs` | `HistorySeries[]`. 지금부터 `spanSecs` 이전까지. 점이 많으면 240개 안팎으로 솎는다 |
| `refresh` | 없음 | 없음. 조회를 시작하기만 한다. 결과는 `usage-changed`로 알린다 |
| `get_settings` | 없음 | `Settings` |
| `update_settings` | `settings` | 실제로 적용된 `Settings`. `position`, `autostart`, `phoneTopic`은 무시한다 (앱이 관리한다). `phoneAlerts`를 처음 켜면 `phoneTopic`을 만들어 돌려준다. `apiBudgets`는 이미 등록한 API의 예산만 바꾼다 |
| `set_api_key` | `provider`, `key` | 바뀐 `Settings`. 키는 OS 보안 저장소에만 두고 다시 돌려주지 않는다. `provider`는 `openai-api`나 `claude-api` |
| `delete_api_key` | `provider` | 바뀐 `Settings`. 키, 예산, 그 API의 이력을 함께 지운다 |
| `connect_tool` | `provider` | 없음. 도구가 없으면 공식 설치 스크립트로 설치하고, 로그인하지 않았으면 브라우저 로그인을 연다. 끝나거나 취소할 때까지 돌아오지 않는다 |
| `cancel_connect_tool` | `provider` | 없음. 취소하면 `connect_tool`은 오류 없이 끝난다 |
| `get_connecting` | 없음 | 연결하는 중인 도구만 담은 `{ [provider]: "checking" \| "installing" \| "signing_in" }`. 단계가 바뀌면 `usage-changed`로 알린다 |
| `get_autostart` | 없음 | `boolean` |
| `set_autostart` | `enabled` | 바뀐 뒤의 `boolean`. 설정의 `autostart`에도 남겨, 설치 프로그램이 등록을 지우면 되살린다 |
| `get_connection` | 없음 | `"connected"`, `"replaces_command"`, `"not_connected"`. Claude Code statusline의 연결 상태 |
| `set_connected` | `connected` | 바뀐 뒤의 연결 상태 |
| `test_phone_alert` | 없음 | 없음. 휴대폰에 시험 알림을 보낸다. `phoneAlerts`가 꺼져 있으면 아무것도 하지 않는다 |
| `open_settings` | 없음 | 없음. 이미 열려 있으면 앞으로 가져온다 |
| `get_version` | 없음 | 앱의 버전. `"0.2.0"` 같은 문자열 |
| `fit_widget` | `width`, `height` | 없음. 위젯 창의 크기를 내용에 맞춘다. 화면 밖으로 나가지 않게 자리도 옮긴다 |

## 이벤트

| 이름 | 페이로드 | 언제 |
|---|---|---|
| `usage-changed` | 없음 | 보여줄 값이나 상태가 달라졌을 때. 받은 쪽이 필요한 것을 다시 읽는다 |
| `settings-changed` | `Settings` | 설정 창이나 트레이에서 설정이 바뀌었을 때 |
| `peek-changed` | `boolean` | 최소화한 위젯(`visible`이 `false`)을 트레이 아이콘 옆에 잠깐 띄우거나 다시 숨길 때 |

## 형식

- `UsageSnapshot`: `usage-snapshot.schema.json`
- `HistorySeries[]`: `examples/history.json`. `resetsAt`이 달라지는 지점이 리셋이다. 근거가 부족하면 `forecast`가 `null`이다.
- `Settings`: `examples/settings.json`. 데이터 폴더의 `settings.json`도 같은 형식이다.
  `apiBudgets`에는 키를 등록한 API만 있고, 값은 월 예산(달러)이다. 예산을 정하지 않았으면 `null`이다.
  `resetAlerts`는 `off`, `used_up`(다 쓴 한도만), `high`(80% 넘게 쓴 한도도), `all` 가운데 하나다. 0.3.0까지 쓰던 `refillAlerts`가 `false`이면 `off`로 읽는다.
