#!/usr/bin/env bash
# Updates the release before to this one through Sparkle, on a temp copy, without taking focus.
#
#   scripts/release/update-check.sh <old.zip> <release dir> <version> [--keep]
#
# <release dir> holds this release's tandem-<version>.zip, appcast.xml and .delta files,
# published or draft. The appcast's update URLs point at the site, which serves only the
# published latest release, so a local server serves the same files and the feed with
# its URLs pointed there. Every file keeps its EdDSA signature, which the old copy checks
# with the key it shipped with. The feed reaches Sparkle through its SUFeedURL default,
# which the script sets for this run and puts back after.
#
# 1. Unpacks the old release into a temp folder and seeds a session of 3 tabs on a
#    temp profile, launched as scripts/dev/launch-test.sh does.
# 2. Launches it again. Sparkle checks the local feed at once, downloads, and stages
#    the update. tandem logs "update ready to install".
# 3. Quits it with SIGTERM. Sparkle's installer swaps in the new version.
# 4. Checks the copy is now <version> with a valid signature, and launches it on the
#    same profile: every tab comes back, and it quits cleanly.
#
# Prints one PASS or FAIL line per step, and says whether Sparkle took a delta or the
# full archive. Exits 1 if any step failed.
set -euo pipefail

old_zip="${1:?usage: update-check.sh <old.zip> <release dir> <version> [--keep]}"
release="$(cd "${2:?release dir}" && pwd)"
version="${3:?version}"
keep="${4:-}"
domain=com.tandem-browser.tandem

# The feed override goes in the defaults every tandem.app shares. An installed tandem
# checks every hour, so while this runs it could take the test feed and install the
# build on trial. On a runner nothing else runs. On a Mac, quit tandem first.
if pgrep -f '/tandem\.app/Contents/MacOS/tandem-shell( |$)' >/dev/null; then
  echo "tandem is running and would read the test feed. Quit it first." >&2
  exit 1
fi

dir="$(mktemp -d /tmp/tandem-update.XXXXXX)"
mkdir -p "$dir/serve" "$dir/logs" "$dir/install"
failures=0
pass() { echo "PASS update: $1"; }
fail() { echo "FAIL update: $1"; failures=$((failures + 1)); }

server_pid=""
log_pid=""
app_pid=""
had_defaults=0
if defaults export "$domain" "$dir/defaults.plist" 2>/dev/null; then had_defaults=1; fi
cleanup() {
  [[ -n "$app_pid" ]] && kill -KILL "$app_pid" 2>/dev/null || true
  [[ -n "$server_pid" ]] && kill "$server_pid" 2>/dev/null || true
  [[ -n "$log_pid" ]] && kill "$log_pid" 2>/dev/null || true
  # Puts back the human's update defaults, shared with an installed tandem. Import
  # merges, so the domain is cleared first, or the test SUFeedURL would stay and the
  # installed tandem would check a dead local feed from then on.
  defaults delete "$domain" 2>/dev/null || true
  if [[ $had_defaults == 1 ]]; then
    defaults import "$domain" "$dir/defaults.plist"
  fi
  if [[ -n "$keep" || $failures -gt 0 ]]; then echo "kept $dir"; else rm -rf "$dir"; fi
}
trap cleanup EXIT

port=$(python3 -I -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
base="http://127.0.0.1:$port"
for f in "$release"/tandem-"$version".zip "$release"/*.delta; do
  [[ -e "$f" ]] && ln -s "$f" "$dir/serve/"
done
sed "s#https://tandem-browser.com/updates/#$base/#g" "$release/appcast.xml" > "$dir/serve/appcast.xml"
python3 -I -m http.server "$port" --bind 127.0.0.1 --directory "$dir/serve" > "$dir/logs/server.log" 2>&1 &
server_pid=$!

ditto -x -k "$old_zip" "$dir/install"
# The real path: /tmp is a link, and the process list names /private/tmp.
app="$(cd "$dir/install/tandem.app" && pwd -P)"
shell="$app/Contents/MacOS/tandem-shell"
old_version=$(plutil -extract CFBundleShortVersionString raw -o - "$app/Contents/Info.plist")
old_build=$(plutil -extract CFBundleVersion raw -o - "$app/Contents/Info.plist")
echo "updating $old_version ($old_build) to $version through $base/appcast.xml"

defaults delete "$domain" 2>/dev/null || true
defaults write "$domain" SUFeedURL "$base/appcast.xml"
defaults write "$domain" SUEnableAutomaticChecks -bool true
defaults write "$domain" SUAutomaticallyUpdate -bool true
defaults write "$domain" SUHasLaunchedBefore -bool true

log stream --style compact --predicate 'subsystem BEGINSWITH "org.sparkle-project"' > "$dir/logs/sparkle.log" 2>&1 &
log_pid=$!

env_args=()
for e in "TANDEM_PROFILE=$dir/profile" "TANDEM_SOCKET=$dir/tandem.sock" "TANDEM_CEF_CACHE=$dir/cef" \
  TANDEM_LAUNCH_BACKGROUND=1 TANDEM_TELEMETRY=off NO_COLOR=1 RUST_LOG=info,tandem::perf=debug; do
  env_args+=(--env "$e")
done

# Launches the copy hidden, logging to $1, with the rest as URLs. Sets app_pid.
launch() {
  local log=$1 i
  shift
  : > "$log"
  open -g -j -n -a "$app" --stdout "$log" --stderr "$log" "${env_args[@]}" --args "$@"
  for ((i = 0; i < 60; i++)); do
    app_pid=$(pgrep -n -f "^$shell( |\$)" || true)
    [[ -n "$app_pid" ]] && return 0
    sleep 0.25
  done
  return 1
}

# Waits up to $3 seconds for log $1 to hold $2.
wait_for() {
  local i
  for ((i = 0; i < $3 * 4; i++)); do
    grep -q "$2" "$1" && return 0
    sleep 0.25
  done
  return 1
}

# Sends SIGTERM and waits up to 20 s for the app to exit.
stop() {
  local i
  kill -TERM "$app_pid" 2>/dev/null || return 0
  for ((i = 0; i < 80; i++)); do
    kill -0 "$app_pid" 2>/dev/null || { app_pid=""; return 0; }
    sleep 0.25
  done
  return 1
}

tabs=3
urls=()
for ((i = 1; i <= tabs; i++)); do urls+=("data:text/html,<title>tab%20$i</title><p>tab%20$i</p>"); done
# Releases before 0.2.6 log no "launch done", so the old one is ready once its window
# is open. Sparkle checks at once, since the run has no last check time, then
# downloads and stages the update in the background. Quitting before it has staged
# would leave the next check an hour away.
if ! { launch "$dir/logs/old.log" "${urls[@]}" && wait_for "$dir/logs/old.log" 'browser window open' 60; }; then
  fail "the old release did not launch"
  exit 1
fi
if wait_for "$dir/logs/old.log" 'update ready to install' 180; then
  pass "$old_version found $version in the feed, downloaded and staged it"
else
  fail "$old_version never staged $version within 3 minutes"
fi
stop || { fail "the old release did not quit on SIGTERM"; exit 1; }

if grep -q '\.delta HTTP' "$dir/logs/server.log"; then
  pass "took the delta: $(grep -o 'GET /[^ ]*\.delta' "$dir/logs/server.log" | head -1 | cut -c6-)"
elif grep -q '\.zip HTTP' "$dir/logs/server.log"; then
  echo "INFO update: took the full archive, no delta from build $old_build"
fi

# Sparkle's installer runs once the app has quit.
installed=""
for ((i = 0; i < 240; i++)); do
  installed=$(plutil -extract CFBundleShortVersionString raw -o - "$app/Contents/Info.plist" 2>/dev/null || true)
  [[ "$installed" == "$version" ]] && break
  sleep 0.5
done
if [[ "$installed" == "$version" ]]; then
  pass "installed on quit, the copy is now $version"
else
  fail "the copy is still ${installed:-unreadable} 2 minutes after quitting"
  exit 1
fi
if codesign --verify --deep --strict "$app" 2>"$dir/logs/codesign.log"; then
  pass "the updated copy's signature is valid"
else
  fail "the updated copy's signature is broken: $(tail -1 "$dir/logs/codesign.log")"
fi

launch "$dir/logs/new.log" || { fail "$version did not launch after the update"; exit 1; }
if wait_for "$dir/logs/new.log" 'what="launch restore"' 60; then
  restored=$(grep 'what="launch restore"' "$dir/logs/new.log" | head -1 | grep -o 'tabs=[0-9]*' | cut -d= -f2)
  if [[ "$restored" == "$tabs" ]]; then
    pass "$version launched on the old profile with all $tabs tabs"
  else
    fail "$version restored ${restored:-no} tabs of $tabs"
  fi
else
  fail "$version never restored the session after the update"
fi
sleep 2
stop || fail "$version did not quit on SIGTERM"
grep -q 'exited cleanly' "$dir/logs/new.log" || fail "$version did not log a clean exit"

[[ $failures -eq 0 ]] || exit 1
