#!/usr/bin/env bash
# Times pages opened from the command bar with and without loading ahead, on
# live sites, without taking focus. See docs/performance.md and ADR 0054.
#
#   scripts/dev/ahead-test.sh [--app PATH] [--rounds N] [--modes "off lookup warm on"]
#                             [--script FILE] [--env NAME=VALUE]... [--keep]
#
# A script line is what to type, then optionally `@host`: a site the seed
# visits first. See scripts/dev/ahead-sites.txt and the typing probe.
#
# 1. Seeds a profile: one launch types each @host twice, so each is in history
#    with two visits by the human, and in the HTTP cache.
# 2. For each round and mode, clones that profile and CEF cache, launches with
#    TANDEM_LOAD_AHEAD=<mode> and TANDEM_TYPE_SCRIPT, and waits for the typing
#    probe to finish. Modes alternate, so a slow minute on the network hits
#    every mode alike.
# 3. Prints, per mode, the median time from Return to the page committing and
#    to it loading (`what=command open`), the pages loaded ahead and opened, and
#    the peak memory (`what=memory`, sampled each second).
#
# The window shows in front, without focus, for about a minute per run.
set -euo pipefail

app=target/bundle/tandem-shell.app
rounds=2
modes="off lookup warm on"
script=scripts/dev/ahead-sites.txt
keep=0
extra_env=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --app) app="$2"; shift 2 ;;
    --rounds) rounds="$2"; shift 2 ;;
    --modes) modes="$2"; shift 2 ;;
    --script) script="$2"; shift 2 ;;
    --env) extra_env+=("$2"); shift 2 ;;
    --keep) keep=1; shift ;;
    -h|--help) sed -n '2,22p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

app=$(cd "$app" 2>/dev/null && pwd) || { echo "no app at $app. Build it with: just bundle-shell --release" >&2; exit 2; }
script=$(cd "$(dirname "$script")" && pwd)/$(basename "$script")
shell="$app/Contents/MacOS/tandem-shell"
dir=$(mktemp -d /tmp/tandem-ahead.XXXXXX)
pid=""
cleanup() {
  if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then kill -TERM "$pid" 2>/dev/null || true; fi
  if [[ $keep == 1 ]]; then echo "kept $dir"; else rm -rf "$dir"; fi
}
trap cleanup EXIT

# Runs one launch on profile $1 with load-ahead mode $2 and script $3, logging to $4.
run() {
  local base=$1 mode=$2 typed=$3 log=$4 i
  local open_args=(-g -n -a "$app" --stdout "$log" --stderr "$log")
  for e in "TANDEM_PROFILE=$base/profile" "TANDEM_SOCKET=$base/tandem.sock" \
    "TANDEM_CEF_CACHE=$base/cef" TANDEM_LAUNCH_BACKGROUND=1 TANDEM_TELEMETRY=off \
    NO_COLOR=1 "RUST_LOG=info,tandem::perf=debug" TANDEM_MEMORY_SAMPLE_SECS=1 \
    "TANDEM_LOAD_AHEAD=$mode" "TANDEM_TYPE_SCRIPT=$typed" ${extra_env[@]+"${extra_env[@]}"}; do
    open_args+=(--env "$e")
  done
  : > "$log"
  open "${open_args[@]}"
  for ((i = 0; i < 40; i++)); do
    pid=$(pgrep -n -f "^$shell( |\$)" || true)
    [[ -n "$pid" ]] && break
    sleep 0.25
  done
  for ((i = 0; i < 600; i++)); do
    grep -q "typing probe done" "$log" && break
    sleep 0.5
  done
  kill -TERM "$pid" 2>/dev/null || true
  for ((i = 0; i < 60; i++)); do
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.25
  done
  pid=""
}

# The seed types each site's full host twice.
seed="$dir/seed.txt"
{
  echo "gap=20 think=200 dwell=4000"
  grep -o '@[^ ]*$' "$script" | tr -d '@' | while read -r host; do
    echo "$host"
    echo "$host"
  done
} > "$seed"
# The measured script types each line without its @host.
typed="$dir/typed.txt"
sed -E 's/ +@[^ ]*$//' "$script" > "$typed"

echo "seeding history in $dir/seed"
mkdir -p "$dir/seed"
run "$dir/seed" off "$seed" "$dir/seed.log"

for ((r = 1; r <= rounds; r++)); do
  for mode in $modes; do
    base="$dir/r$r-$mode"
    mkdir -p "$base"
    cp -cR "$dir/seed/profile" "$base/profile"
    cp -cR "$dir/seed/cef" "$base/cef"
    echo "round $r, mode $mode"
    run "$base" "$mode" "$typed" "$base.log"
  done
done

python3 - "$dir" "$rounds" $modes <<'EOF'
import re, statistics, sys
dir, rounds, modes = sys.argv[1], int(sys.argv[2]), sys.argv[3:]
def field(line, name):
    m = re.search(rf"\b{name}=(Some\()?(\d+)", line)
    return int(m.group(2)) if m else None
print(f"{'mode':<8}{'opens':>6}{'commit ms':>11}{'loaded ms':>11}{'ahead':>7}{'used':>6}{'peak MB':>9}")
for mode in modes:
    commits, loads, started, used, opens, peaks = [], [], 0, 0, 0, []
    for r in range(1, rounds + 1):
        peak = 0
        for line in open(f"{dir}/r{r}-{mode}.log", errors="replace"):
            if "what=\"command open\"" in line or "what=command open" in line:
                opens += 1
                c, l = field(line, "commit_us"), field(line, "loaded_us")
                if c is not None: commits.append(c / 1000)
                if l is not None: loads.append(l / 1000)
            elif "loading the top match ahead" in line:
                started += 1
            elif "page loaded ahead opened" in line:
                used += 1
            elif "what=memory" in line or "what=\"memory\"" in line:
                t = field(line, "total_mb")
                if t: peak = max(peak, t)
        peaks.append(peak)
    med = lambda xs: f"{statistics.median(xs):.0f}" if xs else "-"
    print(f"{mode:<8}{opens:>6}{med(commits):>11}{med(loads):>11}{started:>7}{used:>6}{med(peaks):>9}")
EOF
