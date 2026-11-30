#!/usr/bin/env bash
# Frees disk held by worktrees nobody is using: their build output, and the dev
# state of worktrees that no longer exist. Never touches code or worktrees.
#
# A worktree's `target/` is stale when all of these hold:
#   - it is not the main checkout and not the one you run this from
#   - nothing runs from it: no process has it as working directory or path
#   - it has no uncommitted changes to tracked files
#   - its branch is merged into origin/main, or it has not built in STALE_DAYS days
#
# Usage: scripts/dev/clean-stale.sh [--yes] [--quiet]. Without --yes it only lists what it
# would free. --quiet prints one line, and only when something was freed. `just ci` runs
# it with both, so disk is reclaimed as a matter of course.
set -euo pipefail

apply=0
quiet=0
for arg in "$@"; do
  case "$arg" in
    --yes) apply=1 ;;
    --quiet) quiet=1 ;;
    *) echo "unknown argument: $arg" >&2; exit 2 ;;
  esac
done
say() { [[ "$quiet" == 1 ]] || echo "$@"; }
stale_days="${STALE_DAYS:-7}"

here="$(git rev-parse --show-toplevel)"
main="$(git worktree list --porcelain | awk '/^worktree /{print substr($0, 10); exit}')"
git fetch --quiet origin main 2>/dev/null || true

# Everything processes run from or point at, once, so each check is a lookup.
busy="$(
  {
    lsof -a -d cwd 2>/dev/null | awk 'NR > 1 {print $NF}'
    ps -axo command=
  } | sort -u
)"

freed=0
remove() {
  local path="$1" why="$2" kb
  kb="$(du -sk "$path" 2>/dev/null | cut -f1)"
  freed=$((freed + ${kb:-0}))
  [[ "$quiet" == 1 ]] || printf '%8s MB  %s  (%s)\n' "$(( ${kb:-0} / 1024 ))" "$path" "$why"
  if [[ "$apply" == 1 ]]; then
    rm -rf "${path:?}"
  fi
}

while IFS= read -r tree; do
  target="$tree/target"
  [[ -d "$target" ]] || continue
  [[ "$tree" == "$main" || "$tree" == "$here" ]] && continue
  if grep -qF -e "$tree/" -e "$tree " <<<"$busy" || grep -qxF "$tree" <<<"$busy"; then
    say "  in use    $tree"
    continue
  fi
  if [[ -n "$(git -C "$tree" status --porcelain --untracked-files=no 2>/dev/null)" ]]; then
    say "  changes   $tree"
    continue
  fi
  if git -C "$tree" merge-base --is-ancestor HEAD origin/main 2>/dev/null; then
    remove "$target" "merged"
  elif [[ -z "$(find "$target" -maxdepth 2 -newermt "-${stale_days} days" -print -quit 2>/dev/null)" ]]; then
    remove "$target" "no build in ${stale_days} days"
  else
    say "  recent    $tree"
  fi
done < <(git worktree list --porcelain | awk '/^worktree /{print substr($0, 10)}')

# Dev state of checkouts that are gone.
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

if [[ "$apply" == 1 ]]; then
  [[ "$quiet" == 1 && "$freed" == 0 ]] || echo "Freed $((freed / 1024)) MB of stale build output."
else
  echo "Would free $((freed / 1024)) MB. Run with --yes to delete."
fi
