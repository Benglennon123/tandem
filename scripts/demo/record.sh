#!/usr/bin/env bash
# Records one take of the README demo, with no clicks or keys at the OS level.
#
#   scripts/demo/record.sh <take dir> [--off-screen]
#
# Launches tandem in the background, records its window, runs a real Claude Code
# in a terminal (scripts/demo/terminal.py) and the human's browsing
# (scripts/demo/human.mjs) side by side, then quits. Leaves in <take dir>:
# tandem.mov and tandem.start, terminal.jsonl, cursor.json and logs.
# Then: scripts/demo/compose.py <take dir> <out.mp4>.
#
# The window shows over other apps for about a minute but never takes the
# keyboard. Recording needs Screen Recording permission for the app running this.
# Agents ask the human before they run it, as AGENTS.md says for the desktop.
# --off-screen runs the same take with the window off screen and records nothing:
# a dry run.
set -euo pipefail

[[ $# -ge 1 ]] || { sed -n '2,17p' "$0"; exit 2; }
take=$1
off_screen=0
[[ "${2:-}" == --off-screen ]] && off_screen=1

here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$take"
take=$(cd "$take" && pwd)

# pyte and Pillow, for the terminal and the compositor.
venv="${TMPDIR:-/tmp}/tandem-demo-venv"
[[ -x "$venv/bin/python" ]] || { python3 -m venv "$venv" && "$venv/bin/pip" install -q pyte pillow; }

recorder="${TMPDIR:-/tmp}/tandem-demo-record-window"
[[ $off_screen == 1 ]] || swiftc -O -o "$recorder" "$here/record-window.swift"

trap '"$here/launch.sh" --stop >/dev/null; pkill -f "claude --strict-mcp-config" 2>/dev/null || true' EXIT
if [[ $off_screen == 1 ]]; then "$here/launch.sh" --off-screen; else "$here/launch.sh" --background; fi
# Let the pull request load before the clip starts.
sleep 7

rec=""
if [[ $off_screen == 0 ]]; then
  "$recorder" "$(cat /tmp/tandem-demo/app.pid)" 300 "$take/tandem.mov" /tmp/tandem-demo/stop-recording \
    > "$take/recorder.log" 2>&1 &
  rec=$!
  for ((i = 0; i < 50; i++)); do grep -q '^started' "$take/recorder.log" && break; sleep 0.2; done
  grep '^started' "$take/recorder.log" > "$take/tandem.start" || { cat "$take/recorder.log" >&2; exit 1; }
fi

"$venv/bin/python" "$here/terminal.py" "$take/terminal.jsonl" > "$take/terminal.log" 2>&1 &
term=$!
node "$here/human.mjs" "$take/cursor.json" > "$take/human.log" 2>&1 &
human=$!
sleep 1.5
touch /tmp/tandem-demo/go
wait "$term" || echo "the terminal ended badly. See $take/terminal.log" >&2
wait "$human" || echo "the human script ended badly. See $take/human.log" >&2
touch /tmp/tandem-demo/stop-recording
[[ -z "$rec" ]] || wait "$rec"
cp /tmp/tandem-demo/logs/app.log /tmp/tandem-demo/logs/server.log "$take/"
cat "$take/human.log"
echo "sent forms:"
cat "$take/server.log"
