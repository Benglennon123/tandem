#!/usr/bin/env bash
# Runs build-cef-codecs.sh as a launchd job and waits for it.
#
#   scripts/release/cef-build-job.sh [build-cef-codecs.sh arguments]
#   scripts/release/cef-build-job.sh --attach     wait for the newest job
#
# The job outlives this shell, so an agent's turn can end or a wait can time out
# without killing the build. It builds from a copy of the script and the patches, so
# the checkout can change meanwhile. Exits with the build's own status.
#
# ProcessType Interactive matters: launchd holds back other jobs' CPU and disk. Don't
# use `launchctl submit`, which does that and also restarts a job each time it ends.
# See "Running a build" in docs/cef-codecs.md.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
runs="$HOME/Library/Logs/tandem/cef-build"
domain="gui/$(id -u)"

# Prints the build's own log lines as they come, then the tail of the log on a failure.
wait_for() {
  local run="$1" label shown=0 total status
  label="tandem.cef-build.$(basename "$run")"
  echo "job $label, log $run/build.log"
  while :; do
    # Read before the log, so nothing written before the end is missed.
    status=""
    if [[ -f "$run/status" ]]; then
      status="$(cat "$run/status")"
    elif ! launchctl print "$domain/$label" >/dev/null 2>&1 && [[ ! -f "$run/status" ]]; then
      echo "the job is gone and left no status. See $run/build.log" >&2
      exit 1
    fi
    total="$(wc -l < "$run/build.log" 2>/dev/null || echo 0)"
    if (( total > shown )); then
      sed -n "$((shown + 1)),${total}p" "$run/build.log" \
        | grep -E '^\[20.*(phase|patch .*: applied|skipping|installed|error)|Build (Succeeded|Failure)' || true
      shown=$total
    fi
    if [[ -n "$status" ]]; then
      launchctl bootout "$domain/$label" 2>/dev/null || true
      if [[ "$status" != 0 ]]; then
        echo "the build failed with status $status:" >&2
        tail -n 30 "$run/build.log" >&2
      fi
      exit "$status"
    fi
    sleep 2
  done
}

if [[ "${1:-}" == --attach ]]; then
  newest="$(find "$runs" -mindepth 1 -maxdepth 1 -type d 2>/dev/null | sort | tail -n 1)"
  [[ -n "$newest" ]] || { echo "no CEF build has run yet" >&2; exit 1; }
  wait_for "$newest"
fi
if [[ "${1:-}" == -h || "${1:-}" == --help ]]; then
  exec "$here/build-cef-codecs.sh" --help
fi

run="$runs/$(date '+%Y%m%d-%H%M%S')-$$"
mkdir -p "$run"
cp "$here/build-cef-codecs.sh" "$run/"
cp -R "${CEF_CODECS_PATCHES:-$here/cef-patches}" "$run/cef-patches"
: > "$run/build.log"

# launchd starts a job with a bare environment, so the build's own settings go along.
CEF_CODECS_PATCHES="$run/cef-patches" python3 - "$run" "$@" <<'PY'
import os, plistlib, sys

run, args = sys.argv[1], sys.argv[2:]
script = 'caffeinate -i "$@"; code=$?; echo "$code" > "$0/status.part"; mv "$0/status.part" "$0/status"'
env = {k: v for k, v in os.environ.items() if k.startswith("CEF_") and k != "CEF_PATH"}
env["PATH"] = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
job = {
    "Label": "tandem.cef-build." + os.path.basename(run),
    "ProcessType": "Interactive",
    "RunAtLoad": True,
    "WorkingDirectory": run,
    "EnvironmentVariables": env,
    "StandardOutPath": run + "/build.log",
    "StandardErrorPath": run + "/build.log",
    "ProgramArguments": ["/bin/bash", "-c", script, run, run + "/build-cef-codecs.sh", *args],
}
with open(run + "/job.plist", "wb") as f:
    plistlib.dump(job, f)
PY
launchctl bootstrap "$domain" "$run/job.plist"
echo "the build goes on if this stops waiting. just build-cef-codecs --attach waits again."
wait_for "$run"
