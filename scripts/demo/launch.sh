#!/usr/bin/env bash
# Sets up the README demo: "my app" on localhost:3000, and tandem on a tidy temp
# profile at a fixed window size. See scripts/demo/README.md.
#
#   scripts/demo/launch.sh [--app PATH] [--size WxH] [--background] [--off-screen]
#   scripts/demo/launch.sh --stop
#
# Everything lives in /tmp/tandem-demo, never the human's own profile. Each launch
# starts from a fresh profile: a pull request in front, a few public pages behind
# it, and no agent tabs. DevTools listen on 127.0.0.1:9333 and the instant driver
# on /tmp/tandem-demo/driver.sock, for scripts/demo/human.mjs. Agents ask before
# they can commit, as always, so "Create account" waits for an Allow.
#
# --background launches with `open -g`: the window shows over other apps but the
# keyboard stays where it was. --off-screen also puts the window far off screen,
# for a dry run. Without either the window opens in front.
# --stop quits tandem and the app server with SIGTERM.
set -euo pipefail

root=$(git rev-parse --show-toplevel)
app="$root/target/bundle/tandem-shell.app"
size=1280x800
background=0
off_screen=0
stop=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --app) app="$2"; shift 2 ;;
    --size) size="$2"; shift 2 ;;
    --background) background=1; shift ;;
    --off-screen) background=1; off_screen=1; shift ;;
    --stop) stop=1; shift ;;
    -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

# A short path: a Unix socket path holds at most 104 bytes.
dir=/tmp/tandem-demo

# Sends SIGTERM to the pid in file $1 and waits up to 15 s for it to go.
stop_pid() {
  local file=$1 pid i
  [[ -f "$file" ]] || return 0
  pid=$(cat "$file")
  rm -f "$file"
  kill -TERM "$pid" 2>/dev/null || return 0
  for ((i = 0; i < 60; i++)); do
    kill -0 "$pid" 2>/dev/null || return 0
    sleep 0.25
  done
  kill -KILL "$pid" 2>/dev/null || true
}

stop_all() {
  stop_pid "$dir/app.pid"
  stop_pid "$dir/server.pid"
}

if [[ $stop == 1 ]]; then
  stop_all
  echo "stopped the demo"
  exit 0
fi

app=$(cd "$app" 2>/dev/null && pwd) || { echo "no app at $app. Build it with: just bundle-shell --release" >&2; exit 2; }
shell="$app/Contents/MacOS/tandem-shell"
[[ -x "$shell" ]] || { echo "no app at $app. Build it with: just bundle-shell --release" >&2; exit 2; }

stop_all
rm -rf "$dir"
mkdir -p "$dir/profile" "$dir/logs"

# "My app": the bench sign-up fixture, served like a dev server.
python3 -I "$root/scripts/demo/app_server.py" --port 3000 > "$dir/logs/server.log" 2>&1 &
echo $! > "$dir/server.pid"
for ((i = 0; i < 40; i++)); do
  curl -sf -o /dev/null http://127.0.0.1:3000/signup && break
  sleep 0.25
done
curl -sf -o /dev/null http://127.0.0.1:3000/signup \
  || { echo "the app server did not start. See $dir/logs/server.log" >&2; exit 1; }

# Public pages only. No accounts, nothing private.
cat > "$dir/profile/session.json" <<'EOF'
{
  "version": 8,
  "active_space": 0,
  "spaces": [
    {
      "name": "Work",
      "tabs": [
        { "url": "https://github.com/Benglennon123/tandem/pull/542", "title": "Tell people from the maker and automation in telemetry" },
        { "url": "https://docs.rs/tokio/latest/tokio/", "title": "tokio - Rust" },
        { "url": "https://developer.mozilla.org/en-US/docs/Web/HTML/Element/form", "title": "<form>: The Form element - HTML | MDN" },
        { "url": "https://tandem-browser.com/", "title": "tandem" }
      ],
      "active": 0
    },
    {
      "name": "Personal",
      "tabs": [
        { "url": "https://en.wikipedia.org/wiki/Tandem_bicycle", "title": "Tandem bicycle - Wikipedia" }
      ],
      "active": 0
    }
  ]
}
EOF
# Skip the welcome.
echo '{ "welcome": { "shown": true } }' > "$dir/profile/settings.json"

# Launch Services does not pass this shell's environment on, so each goes by --env.
env_vars=(
  "TANDEM_PROFILE=$dir/profile" "TANDEM_SOCKET=$dir/tandem.sock" "TANDEM_CEF_CACHE=$dir/cef"
  "TANDEM_BENCH_WINDOW=$size" "TANDEM_INSTANT_DRIVER=$dir/driver.sock"
  "TANDEM_CHROMIUM_SWITCHES=--remote-debugging-port=9333 --remote-allow-origins=*"
  TANDEM_TELEMETRY=off NO_COLOR=1 RUST_LOG=info
)
open_args=(-n -a "$app" --stdout "$dir/logs/app.log" --stderr "$dir/logs/app.log")
if [[ $background == 1 ]]; then
  open_args=(-g "${open_args[@]}")
  env_vars+=(TANDEM_LAUNCH_BACKGROUND=1)
  [[ $off_screen == 1 ]] && env_vars+=(TANDEM_BENCH_OFF_SCREEN=1)
fi
for e in "${env_vars[@]}"; do open_args+=(--env "$e"); done
open "${open_args[@]}"

for ((i = 0; i < 40; i++)); do
  pid=$(pgrep -n -f "^$shell( |\$)" || true)
  [[ -n "$pid" ]] && break
  sleep 0.25
done
[[ -n "${pid:-}" ]] || { echo "tandem did not start. See $dir/logs/app.log" >&2; exit 1; }
echo "$pid" > "$dir/app.pid"
for ((i = 0; i < 120; i++)); do
  [[ -S "$dir/tandem.sock" ]] && curl -sf -o /dev/null http://127.0.0.1:9333/json/version && break
  sleep 0.25
done
[[ -S "$dir/tandem.sock" ]] || { echo "tandem has no MCP socket yet. See $dir/logs/app.log" >&2; exit 1; }
curl -sf -o /dev/null http://127.0.0.1:9333/json/version \
  || { echo "tandem has no DevTools on 9333. A build with a real keychain key takes no switches." >&2; exit 1; }

echo "tandem is up in a ${size} window"
