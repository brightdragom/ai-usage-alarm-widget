#!/usr/bin/env bash
# webkit2gtk-4.1이 없는 Linux 서버에서 src-tauri까지 검증한다. Docker가 필요하다.
#
#   scripts/linux-shell/run.sh check          전체 검증 (check.cjs --strict)
#   scripts/linux-shell/run.sh smoke 폴더     앱을 가상 화면에서 끝까지 돌려 보고 스크린샷 저장
#   scripts/linux-shell/run.sh run 명령...    같은 환경에서 명령 하나 실행
#
# Linux용 빌드를 확인할 뿐이다. Windows와 macOS의 창 동작은 해당 OS에서 봐야 한다.
# 다른 서비스를 밀어내지 않도록 메모리를 제한한다. gtk 크레이트 하나가 900MB 가까이 쓰므로 기본은 한 번에 하나씩
# 컴파일한다. 메모리가 넉넉하면 MEMORY=4g JOBS=8처럼 늘린다.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
image=ai-usage-widget-shell
docker build -q -t "$image" "$root/scripts/linux-shell" >/dev/null

in_container() {
  # .toolchain/bin의 링크가 그대로 통하도록 호스트와 같은 경로에 마운트한다.
  local mounts=(-v "$root:$root" -v "$HOME/.cargo:$HOME/.cargo" -v "$HOME/.rustup:$HOME/.rustup:ro")
  if [ -d "$HOME/.local/opt" ]; then mounts+=(-v "$HOME/.local/opt:$HOME/.local/opt:ro"); fi
  docker run --rm --init --shm-size 256m \
    --memory "${MEMORY:-1200m}" --memory-swap "${MEMORY:-1200m}" \
    --user "$(id -u):$(id -g)" -w "$root" "${mounts[@]}" \
    -e HOME="$HOME" -e PATH="$root/.toolchain/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin" \
    -e CARGO_BUILD_JOBS="${JOBS:-1}" -e CARGO_PROFILE_DEV_DEBUG=0 -e CARGO_TARGET_DIR="$root/target/linux-shell" \
    "$image" "$@"
}

case "${1:-}" in
  check)
    in_container node scripts/check.cjs --strict
    ;;
  smoke)
    out=${2:?스크린샷을 저장할 폴더가 필요합니다}
    in_container npx vite build
    in_container node scripts/build-bridge.cjs
    in_container cargo build -p ai-usage-widget --features tauri/custom-protocol
    in_container dbus-run-session -- xvfb-run -a -s "-screen 0 1280x1000x24" \
      scripts/linux-shell/smoke.sh "$root/target/linux-shell/debug/ai-usage-widget" "$root/target/linux-shell/shots"
    mkdir -p "$out" && cp "$root"/target/linux-shell/shots/*.png "$out"
    ;;
  run)
    shift
    in_container "$@"
    ;;
  *)
    sed -n '3,6p' "$0" >&2
    exit 2
    ;;
esac
