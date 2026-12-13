#!/usr/bin/env bash
# Frees disk that parallel worktrees hold. Deletes only rebuildable output, never code
# and never a worktree itself. A background job runs it every 15 minutes (see
# scripts/dev/auto-clean.sh), so nobody has to clean by hand.
#
# It frees, in order:
#   1. The `target/` of each idle worktree whose branch is merged into origin/main, or
#      that has not built in TANDEM_STALE_DAYS days (default 3). Idle means no process
#      works in it and it has no uncommitted changes to tracked files.
#      Every other worktree that has not built for an hour loses only its
#      `target/debug/incremental`. That state is never shared between worktrees, so it is
#      most of what each one costs, and losing it only makes the next build of the crates
#      it changed a little slower.
#   2. Dev state (scripts/dev/dev-env.sh) of checkouts that no longer exist, with the
#      caches Chromium keeps for it under ~/Library/Caches/tandem/dev, debug symbols of
#      an old CEF release, and tandem temp folders in /tmp older than two days.
#   3. When the disk still has less than TANDEM_DISK_FREE_GB free (default 60), the
#      `target/` of any worktree with no build or app running from it, least recently
#      built first, until the disk is back above that line. Uncommitted changes don't
#      protect a `target/` here, since deleting it costs only a rebuild.
# The main checkout and the checkout this runs from are never touched. A worktree whose
# `target/` was freed seeds a new one from the main checkout on its next build.
#
# Usage: scripts/dev/clean-stale.sh [--yes] [--quiet] [--if-low]
#   (none)    list what it would free, and the disk's free space
#   --yes     delete it
#   --quiet   print one line, and only when something was freed
#   --if-low  do nothing unless the disk is below TANDEM_DISK_FREE_GB. Takes milliseconds.
set -euo pipefail

apply=0
quiet=0
if_low=0
for arg in "$@"; do
  case "$arg" in
    --yes) apply=1 ;;
    --quiet) quiet=1 ;;
    --if-low) if_low=1 ;;
    *) echo "unknown argument: $arg" >&2; exit 2 ;;
  esac
done
say() { [[ "$quiet" == 1 ]] || echo "$@"; }
stale_days="${TANDEM_STALE_DAYS:-${STALE_DAYS:-3}}"
want_gb="${TANDEM_DISK_FREE_GB:-60}"

here="$(git rev-parse --show-toplevel)"
free_gb() { df -k "$here" | awk 'NR == 2 {print int($4 / 1048576)}'; }
start_gb="$(free_gb)"
if [[ "$if_low" == 1 ]] && ((start_gb >= want_gb)); then
  exit 0
fi

# One run at a time. The background job and a build can both start one.
lock=/tmp/tandem-clean-stale.lock
if ! mkdir "$lock" 2>/dev/null; then
  holder="$(cat "$lock/pid" 2>/dev/null || true)"
  if [[ -n "$holder" ]] && kill -0 "$holder" 2>/dev/null; then
    say "Another clean is running (pid $holder)."
    exit 0
  fi
  rm -rf "$lock"
  mkdir "$lock"
fi
echo $$ >"$lock/pid"
trap 'rm -rf "$lock"' EXIT

# Read the whole list before parsing it. A reader that stops early, like `awk ... exit`,
# kills git with SIGPIPE once there are many worktrees, and pipefail then ends the run.
trees="$(git worktree list --porcelain | sed -n 's/^worktree //p')"
main="${trees%%$'\n'*}"

# Fetch at most hourly, and never wait on a password prompt.
fetched="$(git rev-parse --git-common-dir)/FETCH_HEAD"
if [[ -z "$(find "$fetched" -mmin -60 2>/dev/null)" ]]; then
  GIT_TERMINAL_PROMPT=0 git -c http.lowSpeedLimit=1000 -c http.lowSpeedTime=20 \
    fetch --quiet origin main 2>/dev/null || true
fi

# Every process's command line and working directory, read once. Short command names
# (lsof cuts them to 9 characters) mark processes that build or run from target/.
cwds="$(lsof -a -d cwd 2>/dev/null | awk 'NR > 1 {print $1, $NF}' || true)"
commands="$(ps -axo command= || true)"
mentions() { grep -qF -e "$1/" -e "$1 " <<<"$commands" || grep -qxF "$1" <<<"$commands"; }
# A process works in the tree: an agent session, a shell, an editor, a build.
tree_busy() {
  mentions "$1" && return 0
  awk -v t="$1" '$2 == t || index($2, t "/") == 1 {found = 1} END {exit !found}' <<<"$cwds"
}
# Something builds in the tree or runs from its target/.
target_busy() {
  mentions "$1/target" && return 0
  awk -v t="$1" '($2 == t || index($2, t "/") == 1) && $1 ~ /^(cargo|rustc|clippy|rust-anal|just)/ {found = 1}
    END {exit !found}' <<<"$cwds"
}
# Drop incremental state once a worktree has not built for an hour.
trim_idle() {
  local debug="$1/target/debug"
  [[ -d "$debug/incremental" ]] || return 0
  target_busy "$1" && return 0
  [[ -z "$(find "$debug/deps" "$debug/.fingerprint" -maxdepth 1 -newermt "-60 minutes" -print -quit 2>/dev/null)" ]] || return 0
  remove "$debug/incremental" "no build for an hour, incremental state only"
}
built_at() { stat -f %m "$1/target/debug/deps" 2>/dev/null || stat -f %m "$1/target"; }

freed_kb=0
remove() {
  local path="$1" why="$2" kb
  if [[ "$apply" == 1 ]]; then
    say "  freed     $path  ($why)"
    rm -rf "${path:?}"
  else
    kb="$(du -sk "$path" 2>/dev/null | cut -f1)"
    freed_kb=$((freed_kb + ${kb:-0}))
    printf '%8s MB  %s  (%s)\n' "$((${kb:-0} / 1024))" "$path" "$why"
  fi
}

# 1. Stale worktrees. Others with a target/ and nothing running from it wait for step 3.
spare=()
while IFS= read -r tree; do
  [[ -d "$tree/target" ]] || continue
  [[ "$tree" == "$main" || "$tree" == "$here" ]] && continue
  if tree_busy "$tree"; then
    target_busy "$tree" || spare+=("$(built_at "$tree") $tree")
    say "  in use    $tree"
    trim_idle "$tree"
  elif [[ -n "$(git -C "$tree" status --porcelain --untracked-files=no 2>/dev/null)" ]]; then
    spare+=("$(built_at "$tree") $tree")
    say "  changes   $tree"
    trim_idle "$tree"
  elif git -C "$tree" merge-base --is-ancestor HEAD origin/main 2>/dev/null; then
    remove "$tree/target" "merged"
  elif [[ -z "$(find "$tree/target" -maxdepth 2 -newermt "-${stale_days} days" -print -quit 2>/dev/null)" ]]; then
    remove "$tree/target" "no build in ${stale_days} days"
  else
    spare+=("$(built_at "$tree") $tree")
    say "  recent    $tree"
    trim_idle "$tree"
  fi
done <<<"$trees"

# 2. Dev state of checkouts that are gone, and old temp folders from test runs.
dev_root="$HOME/Library/Application Support/tandem/dev"
if [[ -d "$dev_root" ]]; then
  for dir in "$dev_root"/*/; do
    dir="${dir%/}"
    [[ -d "$dir" ]] || continue
    checkout="$(cat "$dir/checkout" 2>/dev/null || true)"
    if [[ -n "$checkout" && ! -d "$checkout" ]]; then
      remove "$dir" "checkout removed"
    fi
  done
fi
# Chromium keeps each dev profile's caches in the same place under ~/Library/Caches.
# They go once their dev state is gone, or is going in this run.
dev_caches="$HOME/Library/Caches/tandem/dev"
if [[ -d "$dev_caches" ]]; then
  for dir in "$dev_caches"/*/; do
    dir="${dir%/}"
    [[ -d "$dir" ]] || continue
    state="$dev_root/$(basename "$dir")"
    checkout="$(cat "$state/checkout" 2>/dev/null || true)"
    if [[ ! -d "$state" ]]; then
      remove "$dir" "dev state removed"
    elif [[ -n "$checkout" && ! -d "$checkout" ]]; then
      remove "$dir" "checkout removed"
    fi
  done
fi
# Debug symbols of a CEF release tandem no longer builds against.
symbols="$HOME/Library/Caches/tandem/cef-symbols"
cef="$(sed -n '/^name = "cef-dll-sys"$/{n;s/^version = ".*+\(.*\)"$/\1/p;}' "$here/Cargo.lock")"
if [[ -d "$symbols" && -n "$cef" ]]; then
  for dir in "$symbols"/*/; do
    dir="${dir%/}"
    [[ -d "$dir" ]] || continue
    [[ "$(basename "$dir")" == "cef_binary_$cef+"* ]] || remove "$dir" "symbols for an old CEF"
  done
fi
while IFS= read -r dir; do
  [[ -n "$dir" && "$dir" != "$lock" ]] || continue
  mentions "$dir" || mentions "/private$dir" || remove "$dir" "temp folder over two days old"
done < <(find /tmp/ -maxdepth 1 -name 'tandem-*' -mtime +2 2>/dev/null | sed 's#^/tmp//#/tmp/#')

# 3. Low disk: the least recently built go first, until there is room again.
if ((${#spare[@]} > 0)); then
  while IFS= read -r line; do
    tree="${line#* }"
    if [[ "$apply" == 1 ]]; then
      (($(free_gb) < want_gb)) || break
      remove "$tree/target" "disk below $want_gb GB free"
    elif ((start_gb < want_gb)); then
      remove "$tree/target" "if disk stays below $want_gb GB free"
    fi
  done < <(printf '%s\n' "${spare[@]}" | sort -n)
fi

end_gb="$(free_gb)"
stamp=""
[[ -t 1 ]] || stamp="$(date '+%Y-%m-%d %H:%M') "
if [[ "$apply" == 1 ]]; then
  if [[ "$quiet" == 0 || "$end_gb" -gt "$start_gb" ]]; then
    echo "${stamp}Freed $((end_gb - start_gb)) GB. $end_gb GB free."
  fi
  if ((end_gb < want_gb)); then
    echo "${stamp}Still below $want_gb GB free. Everything left is in use. Run scripts/dev/clean-stale.sh to see it." >&2
  fi
else
  echo "Would free about $((freed_kb / 1048576)) GB (clones counted in full, so less in fact). $start_gb GB free now."
  echo "Run with --yes to delete."
fi
