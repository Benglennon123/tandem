#!/usr/bin/env bash
# Seeds this checkout's target/ from a base build, so a new worktree only compiles the
# crates it actually changes, plus the crates that depend on them.
#
# The base is the main checkout's build, or the freshest sibling's when main has none.
# Two steps make the base's build count as this checkout's own:
#   1. Clone the base's compiled output with clonefile(2). APFS clones share disk blocks
#      until one side writes, so the copy takes under a second and almost no space. Incremental state is left out.
#   2. Give every tracked file that matches the base byte for byte the base's mtime.
#      Cargo's crate hashes do not depend on the checkout path, so it then decides
#      freshness exactly as it would in the base, and rebuilds only what differs.
#
# Does nothing when target/ already holds a build. Set TANDEM_NO_SEED=1 to skip it.
# Runs from the post-checkout hook in .githooks and before every build recipe in the
# justfile. `just warm-base` rebuilds the base, and the auto-warm agent
# (scripts/dev/auto-warm.sh) runs it after every pull in the main checkout.
set -euo pipefail

[[ "${TANDEM_NO_SEED:-}" == 1 ]] && exit 0
here="$(git rev-parse --show-toplevel)"

# CMake refuses to run from a cache made in another folder, so a cloned one breaks the
# build as soon as CEF's build script runs again. Without the cache it configures afresh.
drop_foreign_cmake_caches() {
  local cache
  for cache in "$here"/target/debug/build/*/out/build/CMakeCache.txt; do
    [[ -f "$cache" ]] || continue
    grep -qxF "CMAKE_CACHEFILE_DIR:INTERNAL=${cache%/*}" "$cache" || rm -f "$cache"
  done
}

if [[ -d "$here/target/debug/deps" ]]; then
  drop_foreign_cmake_caches
  exit 0
fi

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

command -v python3 >/dev/null || { echo "seed-target: no python3, building from scratch" >&2; exit 0; }
mkdir -p "$here/target/debug"
cd "$here"
# One process does both steps. clonefile(2) clones a whole tree in one call, about 30
# times faster than `cp -c -R`, which clones file by file. Timestamps come along.
python3 - "$base" "$here" <<'PY'
import ctypes, filecmp, os, shutil, subprocess, sys

base, here = sys.argv[1], sys.argv[2]
clonefile = ctypes.CDLL(None, use_errno=True).clonefile
for part in ("deps", "build", "examples", ".fingerprint"):
    src, dst = f"{base}/target/debug/{part}", f"{here}/target/debug/{part}"
    if not os.path.isdir(src):
        continue
    shutil.rmtree(dst, ignore_errors=True)
    if clonefile(src.encode(), dst.encode(), 0) != 0:
        print(f"seed-target: could not clone {src} ({os.strerror(ctypes.get_errno())}), "
              "building from scratch", file=sys.stderr)
        shutil.rmtree(f"{here}/target/debug", ignore_errors=True)
        sys.exit(0)

same = changed = 0
for name in subprocess.run(["git", "ls-files", "-z"], check=True,
                           capture_output=True).stdout.split(b"\0"):
    if not name:
        continue
    ref = os.path.join(base.encode(), name)
    try:
        if os.path.isfile(ref) and filecmp.cmp(name, ref, shallow=False):
            st = os.stat(ref)
            os.utime(name, ns=(st.st_atime_ns, st.st_mtime_ns), follow_symlinks=False)
            same += 1
            continue
    except OSError:
        pass
    changed += 1
print(f"seed-target: reused the build in {base} ({changed} of {same + changed} files differ)",
      file=sys.stderr)
PY
drop_foreign_cmake_caches
