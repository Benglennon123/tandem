#!/usr/bin/env bash
# Checks that SIGTERM quits tandem while DevTools has a tab open, without taking focus.
#
#   scripts/check/quit-check.sh [--app PATH] [--runs N]
#
# Benches drive tandem over Chromium's DevTools port, and a tab opened with
# `/json/new` lives in a Chrome-style window of its own. Each run launches the app
# in the background (`open -g`) on a temp profile with the port open, opens such a
# tab, sends SIGTERM, and must exit within 2 s with the session saved and a clean
# exit logged. Exits 1 if any run failed. See issue #552.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)

app=target/bundle/tandem-shell.app
runs=3
while [[ $# -gt 0 ]]; do
  case "$1" in
    --app) app="$2"; shift 2 ;;
    --runs) runs="$2"; shift 2 ;;
    -h|--help) sed -n '2,10p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

app=$(cd "$app" 2>/dev/null && pwd) || { echo "no app at $app. Build it with: just bundle-shell" >&2; exit 2; }
shell="$app/Contents/MacOS/tandem-shell"
dir=$(mktemp -d /tmp/tandem-quit.XXXXXX)
pid=""
cleanup() {
  if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then kill -KILL "$pid" 2>/dev/null || true; fi
  rm -rf "$dir"
}
trap cleanup EXIT

# A free localhost port for DevTools.
port=$(python3 -I -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
failures=0
for ((r = 1; r <= runs; r++)); do
  run="$dir/run-$r"
  log="$run.log"
  mkdir -p "$run"
  args=(-g -n -a "$app" --stdout "$log" --stderr "$log")
  for e in "TANDEM_PROFILE=$run/profile" "TANDEM_SOCKET=$run/t.sock" "TANDEM_CEF_CACHE=$run/cef" \
    TANDEM_LAUNCH_BACKGROUND=1 TANDEM_TELEMETRY=off NO_COLOR=1 RUST_LOG=info \
    "TANDEM_CHROMIUM_SWITCHES=--remote-debugging-port=$port"; do
    args+=(--env "$e")
  done
  : > "$log"
  open "${args[@]}" --args "data:text/html,<p>quit check</p>"
  pid=""
  for ((i = 0; i < 40; i++)); do
    pid=$(pgrep -n -f "^$shell( |\$)" || true)
    [[ -n "$pid" ]] && break
    sleep 0.25
  done
  for ((i = 0; i < 120; i++)); do grep -q 'launch done' "$log" && break; sleep 0.25; done
  if ! curl -sf -X PUT "http://127.0.0.1:$port/json/new?about:blank" > /dev/null; then
    echo "run $r: FAIL could not open a DevTools tab"
    failures=$((failures + 1))
  fi
  sleep 1
  began=$(python3 -I -c 'import time; print(time.time())')
  problem=$("$here/quit_app.py" "$pid" --timeout 2) || true
  took=$(python3 -I -c "import time; print(f'{time.time() - $began:.1f}')")
  if kill -0 "$pid" 2>/dev/null; then
    echo "run $r: FAIL still running 2 s after SIGTERM"
    kill -KILL "$pid" 2>/dev/null || true
    failures=$((failures + 1))
  elif [[ -n "$problem" ]]; then
    echo "run $r: FAIL tandem $problem"
    failures=$((failures + 1))
  elif ! grep -q 'session and history saved for quit' "$log"; then
    echo "run $r: FAIL quit without saving the session"
    failures=$((failures + 1))
  elif ! grep -q 'exited cleanly' "$log"; then
    echo "run $r: FAIL did not log a clean exit"
    failures=$((failures + 1))
  else
    echo "run $r: quit in ${took} s"
  fi
  pid=""
done
[[ $failures == 0 ]] || { echo "$failures of $runs runs failed"; exit 1; }
