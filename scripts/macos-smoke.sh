#!/bin/bash
# 설명서에 적은 터미널 명령으로 설치하고 실행해 본다. 새로 만든 macOS(CI)에서만 실행한다.
set -euo pipefail
[ -n "${CI:-}" ] || { echo "CI가 아닌 곳에서는 실행하지 않는다"; exit 1; }
dmg=$1 out=$2
data="$HOME/Library/Application Support/dev.ai-usage-widget.desktop"
contents="/Applications/AI Usage Widget.app/Contents/MacOS"
tools=$(mktemp -d)
mkdir -p "$out" "$HOME/.local/bin"

fail() {
  echo "[실패] $1"
  echo "프로세스: $(pgrep -fl ai-usage-widget || echo 없음)"
  echo "창: $("$tools/windows" || true)"
  ls -la "$data" || true
  screencapture -x "$out/failed.png" || true
  exit 1
}
wait_for() { local end=$((SECONDS + $1)); shift; until "$@"; do [ "$SECONDS" -lt "$end" ] || return 1; sleep 1; done; }

cat > "$HOME/.local/bin/claude" <<CLI
#!/bin/sh
case "\$1" in
  auth) echo '{"loggedIn":true,"authMethod":"claude.ai","subscriptionType":"max"}' ;;
  *) echo '{"type":"assistant","usage_report":{"rate_limits":{"limits":[{"kind":"session","group":"session","percent":84,"resets_at":"$(date -u -v+80M +%Y-%m-%dT%H:%M:%SZ)","scope":null}]}}}' ;;
esac
CLI
chmod +x "$HOME/.local/bin/claude"

# 화면에 떠 있는 앱의 창을 "층 너비x높이 x,y"로 적는다. 항상 위에 있는 창은 층이 0보다 크다.
cat > "$tools/windows.swift" <<'SWIFT'
import CoreGraphics
import Foundation
let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
for window in all {
    let owner = window[kCGWindowOwnerName as String] as? String ?? ""
    guard owner.lowercased().contains("usage"), let bounds = window[kCGWindowBounds as String] as? [String: Any] else { continue }
    func number(_ value: Any?) -> Int { (value as? NSNumber)?.intValue ?? 0 }
    print("\(number(window[kCGWindowLayer as String])) \(number(bounds["Width"]))x\(number(bounds["Height"])) \(number(bounds["X"])),\(number(bounds["Y"]))")
}
SWIFT
swiftc -o "$tools/windows" "$tools/windows.swift"
widget() { "$tools/windows" | grep -m1 -E ' 320x[0-9]+ '; }
stopped() { ! pgrep -x ai-usage-widget > /dev/null; }

install() {
  hdiutil attach -quiet -nobrowse "$dmg"
  ditto "/Volumes/AI Usage Widget/AI Usage Widget.app" "/Applications/AI Usage Widget.app"
  hdiutil detach -quiet "/Volumes/AI Usage Widget"
  open -a "AI Usage Widget"
}

install
wait_for 40 widget > /dev/null || fail "위젯 창이 뜨지 않음"
[ "$(widget | cut -d' ' -f1)" -gt 0 ] || fail "항상 위가 아님"
wait_for 40 grep -q '"threshold":80' "$data/alerts.json" || fail "도구를 찾아 조회하지 못함"
grep -q '앱 시작: 버전' "$data/log.txt" || fail "문제 기록이 없음"
if grep -q "$(id -un)" "$data/log.txt"; then fail "문제 기록에 계정 이름이 남음"; fi
sleep 2
screencapture -x "$out/widget.png" || echo "화면을 찍지 못함"
echo "[통과] 터미널로 설치하고 실행 - $("$contents/usage-bridge" --version), 창 $(widget)"

pkill ai-usage-widget
wait_for 10 stopped || fail "명령으로 끝나지 않음"
install
wait_for 40 widget > /dev/null || fail "다시 설치한 뒤 위젯 창이 뜨지 않음"
echo "[통과] 종료하고 같은 명령으로 업데이트"
