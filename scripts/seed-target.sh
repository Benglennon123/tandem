#!/usr/bin/env bash
# Seeds this checkout's target/ from a base build, so a new worktree only compiles the
# crates it actually changes, plus the crates that depend on them.
#
# The base is the main checkout's build, or the freshest sibling's when main has none.
# Two steps make the base's build count as this checkout's own:
#   1. Clone the base's compiled output. APFS clones share disk blocks until one side writes,
#      so the copy takes seconds and almost no space. Incremental state is left out.
#   2. Give every tracked file that matches the base byte for byte the base's mtime.
#      Cargo's crate hashes do not depend on the checkout path, so it then decides
#      freshness exactly as it would in the base, and rebuilds only what differs.
#
# Does nothing when target/ already holds a build. Set TANDEM_NO_SEED=1 to skip it.
# Runs from the post-checkout hook in .githooks and before every build recipe in the
# justfile. `just warm-base` rebuilds the base, and the post-merge hook runs it after
# every pull in the main checkout.
set -euo pipefail

[[ "${TANDEM_NO_SEED:-}" == 1 ]] && exit 0
here="$(git rev-parse --show-toplevel)"
[[ -d "$here/target/debug/deps" ]] && exit 0

# A usable base has a build and no build in progress, which could leave files half written.
usable() {
  local debug="$1/target/debug"
  [[ -d "$debug/deps" && -d "$debug/.fingerprint" ]] || return 1
  ! lsof -t "$debug/.cargo-lock" "$debug/.cargo-build-lock" >/dev/null 2>&1
}

trees="$(git worktree list --porcelain | awk '/^worktree /{print substr($0, 10)}')"
main="$(head -n1 <<<"$trees")"
base=""
if [[ "$main" != "$here" ]] && usable "$main"; then
  base="$main"
else
  best_time=0
  while IFS= read -r tree; do
    [[ "$tree" == "$here" ]] && continue
    usable "$tree" || continue
    built="$(stat -f %m "$tree/target/debug/deps")"
    if ((built > best_time)); then
      base="$tree"
      best_time="$built"
    fi
  done <<<"$trees"
fi
[[ -n "$base" ]] || exit 0

mkdir -p "$here/target/debug"
for part in deps build examples .fingerprint; do
  [[ -d "$base/target/debug/$part" ]] || continue
  if ! cp -c -R -p "$base/target/debug/$part" "$here/target/debug/"; then
    echo "seed-target: could not clone $base/target, building from scratch" >&2
    rm -rf "${here:?}/target/debug"
    exit 0
  fi
done

same=0
changed=0
cd "$here"
while IFS= read -r -d '' file; do
  if [[ -f "$base/$file" ]] && cmp -s "$file" "$base/$file"; then
    touch -h -r "$base/$file" "$file"
    same=$((same + 1))
  else
    changed=$((changed + 1))
  fi
done < <(git ls-files -z)

echo "seed-target: reused the build in $base ($changed of $((same + changed)) files differ)" >&2
