# OS 고유 위젯 타당성 (2026-12-28 조사)

결론: 둘 다 만들 수 있지만 지금의 플로팅 위젯을 대체하지 못한다. 갱신 횟수가 제한되거나 패널을 열어야 보이기 때문이다.
하게 된다면 서명을 갖춘 뒤 macOS WidgetKit부터 한다. 문서만 읽고 내린 판단이며 시제품은 만들지 않았다.

| | macOS WidgetKit | Windows 위젯 보드 |
|---|---|---|
| 보이는 곳 | 바탕화면과 알림 센터 | Win + W로 여는 위젯 패널 |
| 만드는 방법 | Swift 위젯 확장(`.appex`)을 앱에 포함 | `IWidgetProvider`를 구현한 별도 프로세스 COM 서버, 화면은 Adaptive Cards |
| 갱신 | 자주 보는 위젯도 하루 40~70회가 보통이고 항목 간격은 5분 이상 | 사용자가 보고 있을 때 `Activate`로 요청받는다. 호출 횟수 제한은 문서에서 찾지 못했다 |
| 배포 조건 | 확장까지 서명해야 한다 | 패키지 ID가 있는 앱만 가능하다. 지금의 NSIS 설치 파일로는 안 되고 MSIX가 필요하다 |
| 지금 코드에서 다시 쓸 수 있는 것 | `usage-core`가 저장한 스냅샷 | `usage-core` 전체 |
| 다시 만들어야 하는 것 | SwiftUI 화면, 샌드박스 안에서 스냅샷을 읽는 경로 | 카드 템플릿, MSIX 패키징 |

## 남은 의문

- macOS 위젯에도 iOS와 같은 갱신 예산이 적용되는지 Apple 문서에 분명히 적혀 있지 않다.
- Tauri 2가 MSIX를 직접 만들 수 있는지 확인하지 못했다.
- 두 OS를 함께 지원한다는 커뮤니티 플러그인 `tauri-plugin-widgets`(0.5.0)가 있다. 시제품을 만들 때 먼저 살펴본다. 품질은 검토하지 않았다.

## 근거

- [Keeping a widget up to date](https://developer.apple.com/documentation/widgetkit/keeping-a-widget-up-to-date)
- [Implement a widget provider in a win32 app](https://learn.microsoft.com/en-us/windows/apps/develop/widgets/implement-widget-provider-win32)
- [Widget provider package manifest](https://learn.microsoft.com/en-us/windows/apps/develop/widgets/widget-provider-manifest)
- [tauri-plugin-widgets: macOS 설정](https://docs.rs/crate/tauri-plugin-widgets/0.4.3/source/docs/guide/setup/macos.md)
