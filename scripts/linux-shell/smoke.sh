#!/usr/bin/env bash
# 가짜 CLI로 앱 전체를 가상 화면에서 돌려 본다. run.sh smoke가 컨테이너 안에서 실행한다.
#   smoke.sh <앱 실행 파일> <스크린샷 폴더>
set -euo pipefail
app=$1 out=$2
work=$(mktemp -d)
# 한글 창 제목을 찾으려면 UTF-8 로캘이 필요하다.
export LC_ALL=C.UTF-8 AI_USAGE_WIDGET_DATA_DIR=$work/data WEBKIT_DISABLE_DMABUF_RENDERER=1 HOME=$work/home
mkdir -p "$out" "$work/bin" "$AI_USAGE_WIDGET_DATA_DIR" "$HOME"
pid=
monitor=
phone=
trap 'kill $pid $monitor $phone 2>/dev/null || true; rm -rf "$work"' EXIT

rm -f "${out:?}/failed.png" # 지난번에 실패한 그림
fail() { echo "실패: $1" >&2; import -window root "$out/failed.png" || true; exit 1; }
# 조건이 참이 될 때까지 최대 $1초 기다린다.
wait_for() { local n=$(($1 * 5)); shift; until "$@" >/dev/null 2>&1; do n=$((n - 1)); [ $n -gt 0 ] || return 1; sleep 0.2; done; }
window() { xdotool search --onlyvisible --name "^$1\$"; }
geometry() { xdotool getwindowgeometry --shell "$(window "AI Usage Widget")"; }
setting() { grep -q "$1" "$AI_USAGE_WIDGET_DATA_DIR/settings.json"; }
stopped() { ! kill -0 "$1" 2>/dev/null; }

soon=$(date -u -d '+80 minutes' +%Y-%m-%dT%H:%M:%SZ) later=$(date -u -d '+20 hours' +%Y-%m-%dT%H:%M:%SZ)
cat > "$work/bin/claude" <<CLI
#!/bin/sh
case "\$1" in
  auth) echo '{"loggedIn":true,"authMethod":"claude.ai","subscriptionType":"max"}' ;;
  *) echo '{"type":"assistant","usage_report":{"rate_limits":{"limits":[{"kind":"session","group":"session","percent":84,"resets_at":"$soon","scope":null},{"kind":"weekly_all","group":"weekly","percent":31,"resets_at":"$later","scope":null}]}}}' ;;
esac
CLI
cat > "$work/bin/codex" <<CLI
#!/bin/sh
if [ "\$1" = login ]; then sleep 3; touch "$work/signed-in"; exit; fi
read -r line; echo '{"id":1,"result":{}}'; read -r line; read -r line
if [ -e "$work/signed-in" ]; then
  echo '{"id":2,"result":{"rateLimits":{"primary":{"usedPercent":81,"windowDurationMins":300,"resetsAt":$(date -d "$soon" +%s)}}}}'
else
  echo '{"id":2,"error":{"code":-32600,"message":"codex account authentication required to read rate limits"}}'
fi
CLI
chmod +x "$work/bin/"*
cat > "$AI_USAGE_WIDGET_DATA_DIR/settings.json" <<JSON
{"theme":"light","apiBudgets":{"openai-api":100},"programs":{"claude-code":"$work/bin/claude","codex":"$work/bin/codex"}}
JSON

# ntfy와 텔레그램 서버를 대신해 받은 것을 한 줄씩 적는다. 시험할 때마다 외부로 보내지 않는다.
# 봇에게 말을 건 것처럼 하려면 started 파일에 연결 번호를 적고, 사용량을 물은 것처럼 하려면 asked 파일을 만든다.
export AI_USAGE_WIDGET_PHONE_URL=http://127.0.0.1:18080
node -e '
  require("http").createServer((request, response) => {
    let body = "";
    request.on("data", (part) => (body += part)).on("end", () => {
      const fs = require("fs"), [log, started, asked] = process.argv.slice(1), text = decodeURIComponent(body.replaceAll("+", " "));
      if (request.url.endsWith("/getMe")) return response.end(`{"ok":true,"result":{"username":"my_usage_bot"}}`);
      if (request.url.endsWith("/getUpdates")) {
        const message = (id, text) => `{"update_id":${id},"message":{"from":{"id":42,"is_bot":false},"chat":{"id":42,"type":"private"},"date":${Math.floor(Date.now() / 1000)},"text":"${text}"}}`;
        const messages = [fs.existsSync(started) && message(1, `/start ${fs.readFileSync(started, "utf8").trim()}`), fs.existsSync(asked) && message(2, "/usage")];
        const received = Math.max(new URLSearchParams(body).get("offset") ?? 0, 1) - 1;
        return response.end(`{"ok":true,"result":[${messages.slice(received).filter(Boolean)}]}`);
      }
      if (request.url.endsWith("/setMyCommands")) return response.end(`{"ok":true,"result":true}`);
      fs.appendFileSync(log, `${request.method} ${request.url} ${request.headers.at ?? "now"} ${text}\n`);
      response.end(`{"ok":true,"result":{}}`);
    });
  }).listen(18080, "127.0.0.1");
' "$work/phone" "$work/started" "$work/asked" & phone=$!
# 브라우저를 대신해 열려고 한 주소를 적는다.
mkdir "$work/browser" && printf '#!/bin/sh\necho "$1" >> "%s"\n' "$work/opened" > "$work/browser/xdg-open" && chmod +x "$work/browser/xdg-open"
export PATH=$work/browser:$PATH

# 앱이 운영체제에 실제로 보낸 알림을 엿듣는다.
dbus-monitor --session "interface='org.freedesktop.Notifications'" > "$work/notifications" 2>&1 & monitor=$!
"$app" & pid=$!
wait_for 20 window "AI Usage Widget" || fail "위젯 창이 뜨지 않음"
wait_for 20 grep -q '"threshold":80' "$AI_USAGE_WIDGET_DATA_DIR/alerts.json" || fail "84%인데 80% 알림이 기록되지 않음"
sleep 2
import -window root "$out/widget.png"
eval "$(geometry)"
[ "$WIDTH" = 320 ] && [ "$HEIGHT" -gt 150 ] && [ "$HEIGHT" -lt 500 ] || fail "창 크기가 내용에 맞지 않음: ${WIDTH}x$HEIGHT"
echo "창 크기 ${WIDTH}x$HEIGHT, 위치 $X,$Y"

xdotool windowmove "$(window "AI Usage Widget")" 200 150
wait_for 5 setting '"x": 200' || fail "옮긴 위치가 저장되지 않음"

timeout 10 "$app" || fail "두 번째 실행이 바로 끝나지 않음"
kill -0 "$pid" || fail "두 번째 실행 뒤 원래 앱이 죽음"

# Claude 이름 줄의 오른쪽 끝에 있는 단추로 그래프를 접으면 창이 줄고, 다시 누르면 돌아온다.
eval "$(geometry)"; full=$HEIGHT
shorter() { eval "$(geometry)"; [ "$HEIGHT" -lt "$((full - 10))" ]; }
restored() { eval "$(geometry)"; [ "$HEIGHT" = "$full" ]; }
xdotool mousemove 499 200 click 1
wait_for 5 shorter || fail "그래프를 접어도 창이 줄지 않음"
wait_for 5 setting '"claude-code"$' || fail "접은 상태가 저장되지 않음"
import -window root "$out/collapsed.png"
xdotool mousemove 499 200 click 1
wait_for 5 restored || fail "그래프를 펼쳐도 창이 돌아오지 않음"

# 위젯 오른쪽 위에는 새로고침, 설정, 최소화 버튼이 26px 간격으로 있다.
xdotool mousemove $((200 + 320 - 54)) $((150 + 20)) click 1
wait_for 15 window "AI Usage Widget 설정" || fail "설정 창이 열리지 않음"
# 도구 목록까지 스크롤하지 않고 누를 수 있게 창을 키운다.
xdotool windowsize "$(window "AI Usage Widget 설정")" 460 900
sleep 2
import -window "$(window "AI Usage Widget 설정")" "$out/settings.png"

# Codex를 맨 위로 올린다.
xdotool mousemove 397 834 click 1
ordered() { tr -d ' \n' < "$AI_USAGE_WIDGET_DATA_DIR/settings.json" | grep -q '"providerOrder":\["codex","claude-code"'; }
wait_for 5 ordered || fail "순서가 바뀌지 않음 (settings.png에서 화살표의 위치가 바뀌었는지 확인)"
sleep 1

# 맨 위로 온 Codex의 "로그인"을 누른다. 가짜 CLI는 3초 뒤에 로그인되고, 그 뒤로 81%를 돌려준다.
xdotool mousemove 46 767 click 1
sleep 1.5
import -window "$(window "AI Usage Widget 설정")" "$out/signing-in.png"
wait_for 15 grep -q '"codex' "$AI_USAGE_WIDGET_DATA_DIR/alerts.json" || fail "로그인 버튼을 눌러도 Codex의 값이 나오지 않음 (settings.png에서 버튼의 위치가 바뀌었는지 확인)"
import -window "$(window "AI Usage Widget")" "$out/ordered.png"

hidden() { ! window "AI Usage Widget"; }
# 설정 창의 "위젯 표시"를 끈다. 창 관리자가 없어 설정 창은 화면의 왼쪽 위에 뜬다.
xdotool mousemove 28 232 click 1
wait_for 5 hidden || fail "표시를 꺼도 위젯이 숨지 않음 (settings.png에서 체크 상자의 위치가 바뀌었는지 확인)"
setting '"visible": false' || fail "숨긴 상태가 저장되지 않음"
kill -0 "$pid" || fail "위젯을 숨기자 앱이 끝남"
timeout 10 "$app" || fail "숨긴 상태에서 두 번째 실행이 끝나지 않음"
wait_for 5 window "AI Usage Widget" || fail "다시 실행해도 위젯이 나타나지 않음"

# 위젯의 최소화 버튼. 트레이 아이콘에 마우스를 올리는 것은 Linux에서 볼 수 없어 windows-smoke.ps1이 확인한다.
xdotool mousemove $((200 + 320 - 28)) $((150 + 20)) click 1
wait_for 5 hidden || fail "최소화해도 위젯이 숨지 않음"
timeout 10 "$app" || fail "최소화한 상태에서 두 번째 실행이 끝나지 않음"
wait_for 5 window "AI Usage Widget" || fail "최소화한 뒤 다시 실행해도 위젯이 나타나지 않음"
eval "$(geometry)"
[ "$X,$Y" = 200,150 ] || fail "최소화한 뒤 원래 자리로 돌아오지 않음: $X,$Y"

# 설정 창을 끝까지 내려 맨 아래에서 두 번째인 "고급"을 펼치고 "Claude Code에 연결"을 누른다. 위젯과 겹치지 않는 왼쪽 끝을 쓴다.
claude_settings=$HOME/.claude/settings.json
mkdir -p "$HOME/.claude" && echo '{"model":"opus","statusLine":{"type":"command","command":"echo mine"}}' > "$claude_settings"
eval "$(xdotool getwindowgeometry --shell "$(window "AI Usage Widget 설정")")"
scroll_down() { xdotool mousemove 90 $((HEIGHT - 60)) click --repeat 40 --delay 20 5; sleep 1; }
scroll_down
import -window "$(window "AI Usage Widget 설정")" "$out/advanced.png"
xdotool mousemove 50 $((HEIGHT - 65)) click 1
sleep 0.5
scroll_down
xdotool mousemove 50 $((HEIGHT - 70)) click 1
wait_for 5 grep -q usage-bridge "$claude_settings" || fail "연결 버튼을 눌러도 statusline이 연결되지 않음"
status_line=$(node -p 'JSON.parse(require("fs").readFileSync(process.argv[1])).statusLine.command' "$claude_settings")
usage() { echo "{\"rate_limits\":{\"five_hour\":{\"used_percentage\":$1,\"resets_at\":$(($(date -d "$soon" +%s) + $2))}}}" | sh -c "$status_line"; }
[ "$(usage 96 0)" = mine ] || fail "연결한 뒤 원래 statusline이 나오지 않음"
wait_for 3 grep -q '"threshold":95' "$AI_USAGE_WIDGET_DATA_DIR/alerts.json" || fail "statusline으로 보낸 96%가 앱에 반영되지 않음"
# 한도를 다 쓴 뒤 다음 기간이 시작되면 알린다.
usage 100 0 >/dev/null
wait_for 3 grep -q '"claude-code/five_hour":{"used":100' "$AI_USAGE_WIDGET_DATA_DIR/alerts.json" || fail "다 쓴 한도가 기록되지 않음"
usage 2 18000 >/dev/null
wait_for 3 grep -q '"claude-code/five_hour":{"used":2,' "$AI_USAGE_WIDGET_DATA_DIR/alerts.json" || fail "초기화된 한도가 새 기간으로 기록되지 않음"
wait_for 3 grep -q '5시간 한도 · 사용 100% → 2%' "$work/notifications" || { cat "$work/notifications"; fail "초기화 알림이 운영체제에 가지 않음"; }
grep -q '7일 한도가 하루 안에 초기화됩니다' "$work/notifications" || fail "7일 한도의 하루 전 알림이 운영체제에 가지 않음"
grep -o 'string "Claude Code [^"]*"' "$work/notifications" | sort -u
xdotool mousemove 50 $((HEIGHT - 70)) click 1
wait_for 5 grep -q '"command": *"echo mine"' "$claude_settings" || fail "연결을 해제해도 원래 statusline으로 돌아오지 않음"
import -window root "$out/connected.png"

kill "$pid"; wait_for 5 stopped "$pid" || fail "종료되지 않음"

"$app" & pid=$!
wait_for 20 window "AI Usage Widget" || fail "다시 켰을 때 창이 뜨지 않음"
sleep 2
eval "$(geometry)"
[ "$X,$Y" = 200,150 ] || fail "저장한 위치로 돌아오지 않음: $X,$Y"
# 웹뷰는 자식 프로세스에서 돈다. 공유 메모리가 겹쳐 세어지므로 메모리 합계는 실제보다 크다.
family() { ps -o pid= --ppid "$pid" -p "$pid"; }
cpu() { local sum=0 p; for p in $(family); do sum=$((sum + $(awk '{print $14+$15}' "/proc/$p/stat"))); done; echo "$sum"; }
rss=$(ps -o rss= -p "$(family | paste -sd, | tr -d ' ')" | awk '{s+=$1} END {print int(s/1024)}')
before=$(cpu); sleep 10; after=$(cpu)
echo "메모리 합계 ${rss}MB, 유휴 CPU $(awk "BEGIN {printf \"%.1f\", ($after-$before)/10}")%"

# 켜기 전에는 휴대폰 알림 서버로 아무것도 보내지 않는다. 다시 켤 때 휴대폰 알림도 켠다.
[ ! -e "$work/phone" ] || { cat "$work/phone"; fail "켜지 않은 휴대폰 알림을 보냄"; }

# 가로 배치. 도구 세 개가 한 줄에 놓이고, 오른쪽에 두었으면 왼쪽으로 펼쳐 화면 안에 남는다.
kill "$pid"; wait_for 5 stopped "$pid" || fail "종료되지 않음"
node -e '
  const fs = require("fs"), file = process.argv[1], settings = JSON.parse(fs.readFileSync(file));
  settings.position.x = 900;
  fs.writeFileSync(file, JSON.stringify({ ...settings, layout: "horizontal", phoneAlerts: true, phoneApp: "ntfy" }));
' "$AI_USAGE_WIDGET_DATA_DIR/settings.json"
"$app" & pid=$!
wide() { eval "$(geometry)"; [ "$WIDTH,$X,$Y" = 962,258,150 ]; }
wait_for 20 wide || fail "가로 배치의 크기나 자리가 다름: ${WIDTH:-}x${HEIGHT:-} ${X:-},${Y:-}"
sleep 2
import -window root "$out/horizontal.png"
setting '"x": *900' || fail "앱이 옮긴 자리를 사용자가 정한 자리로 저장함"
echo "가로 배치 ${WIDTH}x$HEIGHT, 위치 $X,$Y"

# 81%를 쓴 Codex의 초기화 시각에 맞춰 한 번만 맡긴다. 도구 이름과 사용률은 보내지 않는다.
wait_for 10 test -s "$work/phone" || fail "휴대폰 알림을 맡기지 않음"
sleep 2
grep -qE "^POST /ai(-[a-z1-9]{4}){3} $(date -d "$soon" +%s) AI 사용 한도가 초기화됐습니다\$" "$work/phone" && [ "$(wc -l < "$work/phone")" = 1 ] ||
  { cat "$work/phone"; fail "휴대폰 알림의 내용이나 횟수가 다름"; }

# ntfy로 받는 설정 화면.
xdotool mousemove $((X + WIDTH - 54)) $((Y + 20)) click 1
wait_for 15 window "AI Usage Widget 설정" || fail "가로 배치에서 설정 창이 열리지 않음"
sleep 2
import -window "$(window "AI Usage Widget 설정")" "$out/phone.png"

# 텔레그램으로 바꾼다. 봇의 토큰을 넣고, 봇에게 말을 걸면 연결된다.
kill "$pid"; wait_for 5 stopped "$pid" || fail "종료되지 않음"
rm "$work/phone"
node -e '
  const fs = require("fs"), file = process.argv[1], settings = JSON.parse(fs.readFileSync(file));
  fs.writeFileSync(file, JSON.stringify({ ...settings, phoneApp: "telegram" }));
' "$AI_USAGE_WIDGET_DATA_DIR/settings.json"
"$app" & pid=$!
wait_for 20 wide || fail "텔레그램으로 바꾼 뒤 위젯이 뜨지 않음"
sleep 2
xdotool mousemove $((X + WIDTH - 54)) $((Y + 20)) click 1
wait_for 15 window "AI Usage Widget 설정" || fail "텔레그램으로 바꾼 뒤 설정 창이 열리지 않음"
settings_window=$(window "AI Usage Widget 설정")
xdotool windowsize "$settings_window" 460 900
sleep 2
import -window "$settings_window" "$out/telegram.png"
xdotool mousemove 90 747 click 1
wait_for 5 grep -qx 'https://t.me/BotFather' "$work/opened" || fail "BotFather를 열지 않음 (telegram.png에서 버튼의 위치가 바뀌었는지 확인)"
token=123456:test-token_test-token_test-token
xdotool mousemove 150 808 click 1
xdotool type "$token"
xdotool key Return
sleep 4
import -window "$settings_window" "$out/telegram-waiting.png"
! setting my_usage_bot || fail "봇에게 말을 걸기 전에 연결함"
xdotool mousemove 50 800 click 1
bot_link='^https://t.me/my_usage_bot?start=[0-9]\{6\}$'
wait_for 5 grep -q "$bot_link" "$work/opened" || fail "봇과의 대화를 열지 않음 (telegram-waiting.png에서 버튼의 위치가 바뀌었는지 확인)"
code=$(grep "$bot_link" "$work/opened" | tail -c 7)
# 번호를 모르는 사람이 먼저 말을 걸면 연결하지 않는다.
[ "$code" = 111111 ] && echo 222222 > "$work/started" || echo 111111 > "$work/started"
sleep 4
! setting my_usage_bot || fail "번호가 다른데 연결함"
echo "$code" > "$work/started"
wait_for 10 setting '"telegramBot": "my_usage_bot"' || fail "봇에게 말을 걸어도 연결되지 않음"
sleep 1
import -window "$settings_window" "$out/telegram-connected.png"
hello="POST /bot$token/sendMessage now chat_id=42&text="
grep -qF "${hello}AI Usage Widget과 연결했습니다" "$work/phone" || { cat "$work/phone"; fail "연결한 뒤 인사를 보내지 않음"; }
! grep -rqF "$token" "$AI_USAGE_WIDGET_DATA_DIR" || fail "데이터 폴더에 토큰이 남음"
# 한도를 다 쓴 뒤 다음 기간이 시작된 것처럼 보낸다.
usage 100 18000 >/dev/null
wait_for 3 grep -q '"claude-code/five_hour":{"used":100' "$AI_USAGE_WIDGET_DATA_DIR/alerts.json" || fail "다시 다 쓴 한도가 기록되지 않음"
[ "$(wc -l < "$work/phone")" = 1 ] || { cat "$work/phone"; fail "초기화되기 전에 텔레그램으로 보냄"; }
usage 2 36000 >/dev/null
wait_for 5 grep -qxF "${hello}Claude Code 5시간 한도가 초기화됐습니다" "$work/phone" || { cat "$work/phone"; fail "초기화를 텔레그램으로 알리지 않음"; }
sleep 2
[ "$(wc -l < "$work/phone")" = 2 ] || { cat "$work/phone"; fail "같은 초기화를 여러 번 알림"; }
touch "$work/asked"
wait_for 5 grep -qF "${hello}Claude Code · " "$work/phone" || { cat "$work/phone"; fail "사용량을 물어도 답하지 않음"; }
grep -qE -- "^- 5시간: 사용 [0-9]+%" "$work/phone" || { cat "$work/phone"; fail "답한 사용량이 다름"; }
echo "통과"
