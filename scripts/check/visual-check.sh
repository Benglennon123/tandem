#!/usr/bin/env bash
# Checks what tandem draws, with nobody at the Mac.
#
#   scripts/check/visual-check.sh [--app PATH] [--out DIR] [--steps a,b,c] [--seed DIR]
#
# --seed copies a profile folder in first, such as one with history.sqlite so the
# Essentials step has sites to show.
#
# Launches the app bundle once per welcome step, in the background, on a fresh
# temp profile, with TANDEM_PROBE_DIR set. The app writes its windows as PNGs and
# its windows and views as probe.json (crates/tandem-ui-mac/src/mac/probe.rs).
# scripts/check/visual-rules.py then checks them. Exits 1 if a rule failed.
# The PNGs stay in --out for a person or a model to look at. See docs/visual-checks.md.
set -euo pipefail

app=target/bundle/tandem-shell.app
out=target/visual
steps=hello,import,essentials,search,permissions,default_browser,agents
seed=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --app) app="$2"; shift 2 ;;
    --out) out="$2"; shift 2 ;;
    --steps) steps="$2"; shift 2 ;;
    --seed) seed="$2"; shift 2 ;;
    -h|--help) sed -n '2,10p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

app=$(cd "$app" 2>/dev/null && pwd) || { echo "no app at $app. Build it with: just bundle-shell" >&2; exit 2; }
shell="$app/Contents/MacOS/tandem-shell"
rm -rf "$out"
mkdir -p "$out"
out=$(cd "$out" && pwd)

pid=""
dir=""
cleanup() {
  if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then kill -KILL "$pid" 2>/dev/null || true; fi
  if [[ -n "$dir" ]]; then rm -rf "$dir"; fi
}
trap cleanup EXIT

IFS=, read -ra list <<< "$steps"
for step in "${list[@]}"; do
  # A short path: a Unix socket path holds at most 104 bytes.
  dir=$(mktemp -d /tmp/tandem-visual.XXXXXX)
  mkdir -p "$dir/profile" "$out/$step"
  # A profile to start from, such as one with history for the Essentials step.
  if [[ -n "$seed" ]]; then cp -R "$seed/." "$dir/profile/"; fi
  # A welcome left open at this step, as if tandem quit there.
  printf '{"welcome":{"shown":true,"resume":{"step":"%s","essentials":[]}}}\n' "$step" > "$dir/profile/settings.json"
  log="$out/$step/app.log"
  open_args=(-g -n -a "$app" --stdout "$log" --stderr "$log")
  for e in "TANDEM_PROFILE=$dir/profile" "TANDEM_SOCKET=$dir/tandem.sock" "TANDEM_CEF_CACHE=$dir/cef" \
    TANDEM_LAUNCH_BACKGROUND=1 TANDEM_TELEMETRY=off NO_COLOR=1 "TANDEM_PROBE_DIR=$out/$step"; do
    open_args+=(--env "$e")
  done
  # The import step shows its passwords checkbox only with passwords on.
  if [[ -n "${TANDEM_PASSWORDS:-}" ]]; then open_args+=(--env "TANDEM_PASSWORDS=$TANDEM_PASSWORDS"); fi
  open "${open_args[@]}"
  pid=""
  for _ in $(seq 1 60); do
    pid=$(pgrep -n -f "^$shell( |\$)" || true)
    grep -qE "visual probe (written|failed)" "$log" 2>/dev/null && break
    /bin/sleep 0.25
  done
  if [[ -n "$pid" ]]; then
    kill -TERM "$pid" 2>/dev/null || true
    for _ in $(seq 1 40); do kill -0 "$pid" 2>/dev/null || break; /bin/sleep 0.25; done
  fi
  pid=""
  rm -rf "$dir"
  dir=""
  echo "probed $step"
done

python3 -I "$(dirname "$0")/visual-rules.py" "$out"
