#!/usr/bin/env bash
# Times tandem's launch and checks that it worked, without taking focus.
#
#   scripts/dev/launch-test.sh [--app PATH] [--tabs N] [--runs N] [--web] [--keep]
#
# Runs the app bundle on its own temp profile, never the human's tandem. It
# launches through Launch Services without activating (`open -g`), with
# TANDEM_LAUNCH_BACKGROUND=1: each window comes to the front for a few seconds
# but the keyboard stays in the app the human is using. See docs/performance.md.
#
# 1. Seeds a session: one launch with --tabs URLs, quit with SIGTERM once done.
# 2. Launches --runs more times. Each one restores that session, and must log
#    every launch phase, restore every tab, commit its first page, leave another
#    app in front, answer an MCP tools/list on its socket, and quit cleanly on
#    SIGTERM.
# 3. Prints each phase per run and the median, in ms. Exits 1 if any check failed.
#
# Pages are data: URLs by default, so runs need no network and the first page
# commits. --web uses https://example.com pages instead.
set -euo pipefail

app=target/bundle/tandem-shell.app
tabs=30
runs=5
web=0
keep=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --app) app="$2"; shift 2 ;;
    --tabs) tabs="$2"; shift 2 ;;
    --runs) runs="$2"; shift 2 ;;
    --web) web=1; shift ;;
    --keep) keep=1; shift ;;
    -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

app=$(cd "$app" 2>/dev/null && pwd) || { echo "no app at $app. Build it with: just bundle-shell --release" >&2; exit 2; }
shell="$app/Contents/MacOS/tandem-shell"
mcp="$app/Contents/MacOS/tandem-mcp"
bundle_id=$(/usr/libexec/PlistBuddy -c "Print CFBundleIdentifier" "$app/Contents/Info.plist")
if [[ ! -x "$shell" ]]; then
  echo "no app at $app. Build it with: just bundle-shell --release" >&2
  exit 2
fi

# A short path: a Unix socket path holds at most 104 bytes.
dir=$(mktemp -d /tmp/tandem-launch.XXXXXX)
# Launch Services does not pass this shell's environment on, so each goes by --env.
env_vars=(
  "TANDEM_PROFILE=$dir/profile" "TANDEM_SOCKET=$dir/tandem.sock" "TANDEM_CEF_CACHE=$dir/cef"
  TANDEM_LAUNCH_BACKGROUND=1 TANDEM_TELEMETRY=off NO_COLOR=1 RUST_LOG=info,tandem::perf=debug
)
# The MCP bridge finds the socket through the environment.
export TANDEM_SOCKET="$dir/tandem.sock"
mkdir -p "$dir/logs"

pid=""
cleanup() {
  if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then kill -KILL "$pid" 2>/dev/null || true; fi
  if [[ $keep == 1 ]]; then echo "kept $dir"; else rm -rf "$dir"; fi
}
trap cleanup EXIT

failures=0
fail() { echo "  FAIL $1"; failures=$((failures + 1)); }

# Launches the app without activating it, logging to $1, with the rest as URLs.
# Sets pid to the new process.
launch() {
  local log=$1 i
  shift
  local open_args=(-g -n -a "$app" --stdout "$log" --stderr "$log")
  for e in "${env_vars[@]}"; do open_args+=(--env "$e"); done
  : > "$log"
  pid=""
  open "${open_args[@]}" --args "$@" || return 1
  for ((i = 0; i < 40; i++)); do
    pid=$(pgrep -n -f "^$shell( |\$)" || true)
    [[ -n "$pid" ]] && return 0
    sleep 0.25
  done
  return 1
}

# Waits up to $2 seconds for $1 to log a launch summary.
wait_done() {
  local log=$1 limit=$2 i
  for ((i = 0; i < limit * 4; i++)); do
    grep -q 'launch done' "$log" && return 0
    kill -0 "$pid" 2>/dev/null || return 1
    sleep 0.25
  done
  return 1
}

# Sends SIGTERM and waits up to 15 s for the app to exit. Kills it and returns 1
# if it does not.
stop() {
  local i
  [[ -n "$pid" ]] || return 0
  kill -TERM "$pid" 2>/dev/null || { pid=""; return 0; }
  for ((i = 0; i < 60; i++)); do
    kill -0 "$pid" 2>/dev/null || { pid=""; return 0; }
    sleep 0.25
  done
  kill -KILL "$pid" 2>/dev/null || true
  pid=""
  return 1
}

# The value of field $2 on the summary line of log $1, or empty.
field() {
  grep 'launch done' "$1" | head -1 | sed $'s/\x1b\\[[0-9;]*m//g' \
    | grep -o "$2=[^ ]*" | head -1 | cut -d= -f2 || true
}

# The bundle id of the app in front. Reads it only: it never changes focus.
front_app() {
  lsappinfo info -only bundleid "$(lsappinfo front)" 2>/dev/null \
    | grep -o 'bundleID="[^"]*"' | cut -d'"' -f2 || true
}

# Asks the running app for its tools over MCP. Prints how many it listed.
mcp_tools() {
  { printf '%s\n' \
      '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"launch-test","version":"1"}}}' \
      '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
      '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'
    sleep 2; } | "$mcp" --no-launch 2>/dev/null \
    | jq -r 'select(.id == 2) | .result.tools | length' 2>/dev/null | head -1 || true
}

urls=()
for ((i = 1; i <= tabs; i++)); do
  if [[ $web == 1 ]]; then urls+=("https://example.com/?tab=$i")
  else urls+=("data:text/html,<title>tab%20$i</title><p>tab%20$i</p>"); fi
done

echo "seeding a session of $tabs tabs in $dir"
if ! launch "$dir/logs/seed.log" "${urls[@]}" || ! wait_done "$dir/logs/seed.log" 60; then
  echo "the seed launch never finished. See $dir/logs/seed.log" >&2
  keep=1
  exit 1
fi
sleep 1
stop || { echo "the seed launch did not quit cleanly. See $dir/logs/seed.log" >&2; keep=1; exit 1; }

phases=(elapsed_us cef_us window_us first_commit_us mcp_us restore_us)
results="$dir/results.tsv"
: > "$results"
for ((r = 1; r <= runs; r++)); do
  log="$dir/logs/run-$r.log"
  echo "run $r"
  if ! launch "$log" || ! wait_done "$log" 30; then
    fail "no launch summary within 30 s"
    stop || true
    continue
  fi
  for p in "${phases[@]}"; do
    [[ -n $(field "$log" "$p") ]] || fail "no $p in the launch summary"
  done
  restored=$(field "$log" tabs)
  [[ "$restored" == "$tabs" ]] || fail "restored ${restored:-no} tabs, expected $tabs"
  if [[ $web == 0 && $(field "$log" first_page_failed) != "false" ]]; then
    fail "the first page did not commit"
  fi
  grep -q 'launched in the background' "$log" || fail "the launch did not run in the background"
  [[ "$(front_app)" != "$bundle_id" ]] || fail "the launch took focus"
  tools=$(mcp_tools)
  [[ "${tools:-0}" -gt 0 ]] || fail "the MCP server listed no tools"
  stop || fail "did not quit within 15 s of SIGTERM"
  if ! grep -q 'exited cleanly' "$log"; then
    if grep -q 'Teardown watchdog expired' "$log"; then
      fail "did not log a clean exit: Chromium's 10 s teardown watchdog ended it. See docs/performance.md"
    else
      fail "did not log a clean exit"
    fi
  fi
  if grep -q 'panicked' "$log"; then fail "panicked"; fi
  row="$r"
  for p in "${phases[@]}"; do row+=$'\t'"$(field "$log" "$p")"; done
  echo "$row" >> "$results"
  sleep 1
done

echo
python3 -I - "$results" <<'EOF'
import statistics, sys
names = ["total", "cef", "window", "first page", "mcp", "restore"]
rows = [line.rstrip("\n").split("\t") for line in open(sys.argv[1]) if line.strip()]
print("run".ljust(8) + "".join(n.rjust(12) for n in names))
def ms(v): return f"{int(v) / 1000:.0f}" if v else "-"
for row in rows:
    print(row[0].ljust(8) + "".join(ms(v).rjust(12) for v in row[1:]))
if rows:
    med = []
    for i in range(1, len(names) + 1):
        vals = [int(r[i]) for r in rows if len(r) > i and r[i]]
        med.append(ms(statistics.median(vals)) if vals else "-")
    print("median".ljust(8) + "".join(v.rjust(12) for v in med))
EOF

if [[ $failures -gt 0 ]]; then
  echo "$failures checks failed. Logs kept in $dir/logs"
  keep=1
  exit 1
fi
echo "all checks passed"
