#!/usr/bin/env bash
# Checks which audio and video formats tandem's visible tabs play, without taking focus.
#
#   scripts/check/media-test.sh [--app PATH] [--suite local|drm|sites|all] [--only TEXT]
#                         [--require codecs] [--json FILE] [--switches "..."] [--keep]
#
# Launches the app bundle on its own temp profile through Launch Services without
# activating and hidden (`open -g -j`), muted, with Chromium's DevTools port open on localhost.
# scripts/check/media-test/run.mjs then plays each case and prints a pass, fail or
# known gap per case. Cases live in scripts/check/media-test/cases.mjs.
#
# Suites: local (default) plays checked-in files and needs no network. drm checks
# Widevine, which tandem keeps out unless TANDEM_WIDEVINE=1, and needs the network.
# sites opens real sites and needs the network.
#
# Cases that need H.264 and AAC are known gaps on a CEF build without proprietary
# codecs. --require codecs makes them failures, to check a codec build.
# --switches adds Chromium switches, such as --disable-accelerated-video-decode.
#
# The Widevine CDM is kept in ~/Library/Caches/tandem-media-test between runs, so
# only the first drm run waits for it to download. Exits 1 if any case failed.
set -euo pipefail

app=target/bundle/tandem-shell.app
keep=0
extra=""
pass=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --app) app="$2"; shift 2 ;;
    --keep) keep=1; shift ;;
    --switches) extra="$2"; shift 2 ;;
    --suite|--only|--require|--json) pass+=("$1" "$2"); shift 2 ;;
    -h|--help) sed -n '2,21p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

command -v node >/dev/null || { echo "media test needs node" >&2; exit 2; }
app=$(cd "$app" 2>/dev/null && pwd) || { echo "no app at $app. Build it with: just bundle-shell" >&2; exit 2; }
shell="$app/Contents/MacOS/tandem-shell"
[[ -x "$shell" ]] || { echo "no app at $app. Build it with: just bundle-shell" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)

# A short path: a Unix socket path holds at most 104 bytes.
dir=$(mktemp -d /tmp/tandem-media.XXXXXX)
cdm_cache="$HOME/Library/Caches/tandem-media-test/WidevineCdm"
port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')

# Muted, and kept playing while the window is in the background.
switches="--remote-debugging-port=$port --mute-audio --autoplay-policy=no-user-gesture-required --disable-background-media-suspend"
switches+=" --disable-renderer-backgrounding --disable-backgrounding-occluded-windows --disable-background-timer-throttling"
switches+="${extra:+ $extra}"
# Launch Services does not pass this shell's environment on, so each goes by --env.
env_vars=(
  "TANDEM_PROFILE=$dir/profile" "TANDEM_SOCKET=$dir/tandem.sock" "TANDEM_CEF_CACHE=$dir/cef"
  TANDEM_LAUNCH_BACKGROUND=1 TANDEM_TELEMETRY=off NO_COLOR=1 RUST_LOG=info
  "TANDEM_CHROMIUM_SWITCHES=$switches"
)
# tandem keeps Widevine out (docs/licenses.md). The drm suite lets it back in.
suite=local
for ((i = 0; i < ${#pass[@]}; i++)); do
  [[ ${pass[i]} == --suite ]] && suite=${pass[i + 1]}
done
[[ $suite == drm || $suite == all ]] && env_vars+=(TANDEM_WIDEVINE=1)

pid=""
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
}
cleanup() {
  stop
  # Keep a CDM the run downloaded, for the next run.
  if [[ ! -d "$cdm_cache" ]] && find "$dir/cef/WidevineCdm" -name '*.dylib' 2>/dev/null | grep -q .; then
    mkdir -p "$(dirname "$cdm_cache")" && cp -R "$dir/cef/WidevineCdm" "$cdm_cache"
  fi
  if [[ $keep == 1 ]]; then echo "kept $dir"; else rm -rf "$dir"; fi
}
trap cleanup EXIT

mkdir -p "$dir/cef"
[[ -d "$cdm_cache" ]] && cp -R "$cdm_cache" "$dir/cef/WidevineCdm"

open_args=(-g -j -n -a "$app" --stdout "$dir/app.log" --stderr "$dir/app.log")
for e in "${env_vars[@]}"; do open_args+=(--env "$e"); done
open "${open_args[@]}" --args about:blank

for ((i = 0; i < 120; i++)); do
  [[ -z "$pid" ]] && pid=$(pgrep -n -f "^$shell( |\$)" || true)
  curl -sf "http://127.0.0.1:$port/json/version" >/dev/null 2>&1 && break
  sleep 0.25
done
if ! curl -sf "http://127.0.0.1:$port/json/version" >/dev/null 2>&1; then
  echo "the app did not open its DevTools port. Log: $dir/app.log" >&2
  keep=1
  exit 2
fi

# Widevine reads a Verified Media Path signature from a .sig file next to the
# framework. Without one, license servers see the app as unverified, and some
# refuse it. See docs/media.md.
if [[ -n "$(find "$app/Contents/Frameworks" -maxdepth 4 -name '*.sig' 2>/dev/null)" ]]; then
  echo "widevine vmp signature: present"
else
  echo "widevine vmp signature: none, so some DRM licenses may be refused"
fi
node "$here/media-test/run.mjs" --port "$port" ${pass[@]+"${pass[@]}"}
