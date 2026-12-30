#!/usr/bin/env bash
# Builds CEF from source with H.264 and AAC decoded by macOS, for tandem's visible tabs.
#
#   scripts/release/build-cef-codecs.sh [--dev] [--work DIR] [--jobs N] [--from PHASE] [--only PHASE]
#
# --dev builds a development CEF for iterating on a patch: not official, so no ThinLTO,
# no PGO and no DCHECKs, in its own out dir, out/Dev_GN_arm64, and only the framework.
# It installs to ~/.local/share/cef-codecs-dev, or CEF_CODECS_INSTALL. Its speed and
# memory are not what we ship, and release builds refuse it.
#
# The official CEF download has no proprietary codecs, so Twitch, X, Vimeo and plain
# .mp4 files fail. This builds the same CEF release that cef-rs pins, with
# proprietary_codecs=true but FFmpeg's Chromium config and no OpenH264, so H.264 and
# AAC decode only through VideoToolbox and AudioToolbox. The patches in cef-patches/
# make that work. It installs the result where cef-dll-sys can use it.
# See docs/cef-codecs.md.
#
# Phases, each safe to re-run:
#   sync     depot_tools, Chromium and CEF at the pinned commit, CEF's patches and ours
#            Skipped when CEF is already at the pinned commit, since gclient sync
#            resets the tree and the next build recompiles what it touched.
#            CEF_CODECS_FORCE_SYNC=1 runs it anyway.
#   gen      our patches checked, then gn gen of out/Release_GN_arm64 with GN_DEFINES.
#            gn gen is skipped when the CEF commit and GN_DEFINES have not changed,
#            since siso reruns gn itself when a BUILD.gn does.
#            CEF_CODECS_FORCE_GEN=1 runs it anyway.
#   build    autoninja of the framework, or of cefclient when an archive is needed
#   distrib  the minimal distribution archive, and its SHA-256
#   install  the result laid out as <install dir>/<cef version>/cef_macos_aarch64
# The archive is needed once per CEF version, for its headers and wrapper sources. When
# ~/.local/share/cef-codecs already holds that version, distrib does nothing and install
# puts the new framework next to those headers. CEF_CODECS_ARCHIVE=1, --from distrib or
# --only distrib makes the archive anyway. With --dev, gen also writes out/Dev_GN_arm64.
#
# One build runs at a time. A second waits for the lock.
# `just build-cef-codecs` runs this through cef-build-job.sh, so it outlives the shell.
#
# The install dir is ~/.local/share/cef-codecs, or CEF_CODECS_INSTALL. It is the
# justfile's default CEF_PATH, so every dev build uses it. It holds only the 340 MB
# distribution, so builds work with the work disk unplugged.
#
# Everything big goes under the work dir: sources, build output, depot_tools and its
# caches, logs. CEF_BUILD_DIR, or /Volumes/cef-build, an APFS image that the script
# attaches when /Volumes/External-ssd/cef-build.sparsebundle exists, or else
# /Volumes/External-ssd/cef-build. Rebuilds are incremental only on APFS.
# Our Chromium patches are read from cef-patches/ next to this script, or
# CEF_CODECS_PATCHES.
# Runs unattended. Exits non-zero on the first failure. Logs go to $WORK/logs.
set -euo pipefail

# The CEF release we build: the 160 beta, the newest commit on CEF branch 8195. Move to
# CEF's stable 160 before a release goes to people. Bump all three together.
cef_version="${CEF_CODECS_VERSION:-160.1.0}"
cef_branch="${CEF_CODECS_BRANCH:-8195}"
cef_commit="${CEF_CODECS_COMMIT:-2ac1e63c992fa2987abb5eb247cd9a2c794cd526}"
# The Chromium to build it on. CEF 160.1.0 names 160.0.8195.19, which lacks security fixes
# that Chrome's stable 160 has, so this takes Chrome's own release instead. Empty uses the
# one CEF names. Drop it once CEF names one as new.
chromium_version="${CEF_CODECS_CHROMIUM-160.0.8195.45}"
# The CEF version in the cef-dll-sys release Cargo.toml pins (158.1.0+158.0.7). cef-rs has
# no 160 yet. CEF 160 still answers for API version 15800, the one these bindings ask for,
# so the install goes where cef-dll-sys looks for 158.0.7. Set it to $cef_version again when
# cef-rs ships 160. See "Bindings" in docs/cef-codecs.md.
cef_rs_version="${CEF_CODECS_RS_VERSION:-158.0.7}"

apfs_image=/Volumes/External-ssd/cef-build.sparsebundle
apfs_work=/Volumes/cef-build
hfs_work=/Volumes/External-ssd/cef-build
# 8 of 12 cores keeps a 24 GB Mac out of swap and leaves room for the human.
jobs="${CEF_BUILD_JOBS:-8}"
from=sync
only=""
dev=0
args=("$@")
work="${CEF_BUILD_DIR:-}"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --dev) dev=1; shift ;;
    --work) work="$2"; shift 2 ;;
    --jobs) jobs="$2"; shift 2 ;;
    --from) from="$2"; shift 2 ;;
    --only) only="$2"; shift 2 ;;
    -h|--help) sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

phases=(sync gen build distrib install)
if [[ -n "$only" ]]; then
  from="$only"
fi
if [[ ! " ${phases[*]} " == *" $from "* ]]; then
  echo "unknown phase: $from (one of ${phases[*]})" >&2
  exit 2
fi

# Two builds in one tree would patch and compile over each other.
if [[ "${CEF_BUILD_LOCKED:-0}" != 1 ]]; then
  lock="$HOME/Library/Caches/tandem-cef-build.lock"
  mkdir -p "$(dirname "$lock")"
  echo "taking the CEF build lock, $lock"
  CEF_BUILD_LOCKED=1 exec lockf -k "$lock" "${BASH:-/bin/bash}" "$0" ${args[@]+"${args[@]}"}
fi

# Release build, arm64 only. Official for the optimizations Chrome ships with (LTO,
# PGO). No symbols and no dSYMs, to save hours and tens of GB. Warnings stay
# warnings, since this Xcode is newer than the one Chromium tests with.
# Chromium sizes the link pool from RAM itself, and refuses concurrent_links with ThinLTO.
# proprietary_codecs turns on the MP4, ADTS and MPEG-2 TS parsers and the OS decoder
# paths. ffmpeg_branding=Chromium leaves FFmpeg's H.264 and AAC decoders out, and
# media_use_openh264=false leaves out OpenH264 and WebRTC's FFmpeg H.264 decoder.
gn_defines="is_official_build=true proprietary_codecs=true ffmpeg_branding=Chromium"
gn_defines+=" media_use_openh264=false"
gn_defines+=" symbol_level=0 blink_symbol_level=0 v8_symbol_level=0 enable_dsyms=false"
gn_defines+=" treat_warnings_as_errors=false"
gn_defines+="${CEF_CODECS_EXTRA_GN_DEFINES:+ $CEF_CODECS_EXTRA_GN_DEFINES}"
release_config=Release_GN_arm64
out_config="$release_config"
# cefclient pulls in the framework and every helper. On macOS make_distrib.py copies
# the framework out of cefclient.app, so cefsimple is not enough.
target=cefclient
install_default="$HOME/.local/share/cef-codecs"
# The development build: the release args with these on top. Not official turns off
# ThinLTO, PGO and the official-only optimizations. DCHECKs default on in a build that
# is not official, which is slower and stops on checks the release never runs.
# CEF builds the release out dir through gclient_hook.py, which knows only
# Release_GN_* and Debug_GN_*, so gen writes this one itself. tandem needs only the
# framework, which links much less than cefclient's helpers and test code.
dev_gn_defines="is_official_build=false dcheck_always_on=false"
if [[ "$dev" == 1 ]]; then
  out_config=Dev_GN_arm64
  install_default="$HOME/.local/share/cef-codecs-dev"
fi
# The install whose headers, wrapper sources and CMake files a new framework goes with.
# Under a borrowed version the shared folder of that name holds the real one, so only this
# build's own install will do.
if [[ "$cef_rs_version" == "$cef_version" ]]; then
  release_tree="${CEF_CODECS_RELEASE_INSTALL:-$HOME/.local/share/cef-codecs}/$cef_version/cef_macos_aarch64"
else
  release_tree="${CEF_CODECS_RELEASE_INSTALL:-${CEF_CODECS_INSTALL:-}}/$cef_rs_version/cef_macos_aarch64"
fi

# Attaches the image through launchd. The process that serves an attached image ends with
# the agent session that started it, which took the image away mid-build. launchd's own
# job has no session to end with.
attach_image() {
  local label="tandem.cef-image.attach" plist domain i
  domain="gui/$(id -u)"
  plist="$(mktemp -d)/attach.plist"
  python3 - "$label" "$apfs_image" "$plist" <<'PY'
import plistlib, sys

label, image, path = sys.argv[1:]
job = {
    "Label": label,
    "RunAtLoad": True,
    "ProcessType": "Interactive",
    "AbandonProcessGroup": True,
    "ProgramArguments": ["/usr/bin/hdiutil", "attach", "-nobrowse", image],
}
with open(path, "wb") as f:
    plistlib.dump(job, f)
PY
  launchctl bootout "$domain/$label" 2>/dev/null || true
  launchctl bootstrap "$domain" "$plist" || return 1
  for (( i = 0; i < 60; i++ )); do
    [[ -d "$apfs_work" ]] && mount | grep -F " on $apfs_work (" >/dev/null && return 0
    sleep 1
  done
  return 1
}

# The work dir. An APFS image keeps sub-second file times, so siso rebuilds only what
# changed. On HFS+ every run is a full build. See docs/cef-codecs.md, Build speed.
if [[ -z "$work" ]]; then
  if [[ -d "$apfs_work/chromium_git" ]] || mount | grep -qF " on $apfs_work ("; then
    work="$apfs_work"
  elif [[ -d "$apfs_image" ]]; then
    attach_image || { echo "could not attach $apfs_image" >&2; exit 1; }
    work="$apfs_work"
  else
    work="$hfs_work"
  fi
fi

download_dir="$work/chromium_git"
depot_tools="$work/depot_tools"
src="$download_dir/chromium/src"
logs="$work/logs"
artifacts="$work/distrib"
install_root="${CEF_CODECS_INSTALL:-$install_default}"
# Under a borrowed version, the default install would replace the build every other
# checkout on this Mac still links, so it takes an explicit folder.
if [[ "$cef_rs_version" != "$cef_version" ]] && [[ -z "${CEF_CODECS_INSTALL:-}" ]]; then
  echo "CEF $cef_version installs as $cef_rs_version for cef-rs. Set CEF_CODECS_INSTALL to a" >&2
  echo "folder of its own, so it does not replace the real $cef_rs_version." >&2
  exit 2
fi
tools="$work/tools"
patches="${CEF_CODECS_PATCHES:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/cef-patches}"

# Whether this run makes the distribution archive. A patch to CEF's public headers or
# wrapper would make the installed ones stale.
archive_needed=0
if [[ "$dev" == 0 ]]; then
  if [[ "${CEF_CODECS_ARCHIVE:-0}" == 1 ]] || [[ "$from" == distrib ]] \
    || [[ ! -f "$release_tree/archive.json" ]] \
    || ! grep -qF "\"$cef_version+" "$release_tree/include/cef_version.h" \
    || grep -qE '^\+\+\+ b/cef/(include|libcef_dll)/' "$patches"/*.patch; then
    archive_needed=1
  fi
fi
if [[ "$archive_needed" == 0 ]]; then
  target=cef_framework
fi

log() {
  printf '[%s] %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$*"
}

die() {
  log "error: $*" >&2
  exit 1
}

# Runs one phase if it is in range. Writes a stamp when it succeeds, for reports.
run_phase() {
  local name="$1"
  local i started=0
  for i in "${phases[@]}"; do
    [[ "$i" == "$from" ]] && started=1
    if [[ "$i" == "$name" ]]; then
      break
    fi
  done
  if [[ "$started" == 0 ]] || { [[ -n "$only" ]] && [[ "$only" != "$name" ]]; }; then
    return 0
  fi
  log "phase $name: start"
  local t0=$SECONDS
  "phase_$name"
  log "phase $name: done in $(( (SECONDS - t0) / 60 )) min"
  date '+%Y-%m-%dT%H:%M:%S' > "$work/.done-$name"
}

check_host() {
  [[ "$(uname -s)" == Darwin ]] || die "builds the macOS distribution, so it needs a Mac"
  [[ "$(uname -m)" == arm64 ]] || die "builds arm64 on an arm64 Mac"
  command -v python3 >/dev/null || die "needs python3"
  command -v git >/dev/null || die "needs git"
  command -v xcodebuild >/dev/null || die "needs Xcode, not just the command line tools"
  # CEF branch 8195 lists Xcode 27.0 with the 27.0 SDK (chromiumembedded.github.io/cef).
  local xcode sdk
  xcode="$(xcodebuild -version | awk 'NR==1 {print $2}')"
  sdk="$(xcrun --sdk macosx --show-sdk-version)"
  log "Xcode $xcode, macOS SDK $sdk"
  if [[ "${xcode%%.*}" -lt 27 ]]; then
    die "CEF $cef_branch needs Xcode 27.0 or newer, found $xcode"
  fi
  mkdir -p "$work" "$logs" "$tools"
  local free_gb
  free_gb="$(df -g "$work" | awk 'NR==2 {print $4}')"
  log "work dir $work, ${free_gb} GB free"
  if [[ ! -d "$src/out/$out_config" ]] && [[ "$free_gb" -lt 150 ]]; then
    die "a first build needs about 150 GB free in $work"
  fi
  # Siso checks each output's mtime against the sub-second time it logged. HFS+ keeps
  # whole seconds, so every output looks stale and each run rebuilds everything.
  local mount fs
  mount="$(df "$work" | awk 'NR==2 {print $NF}')"
  fs="$(diskutil info "$mount" 2>/dev/null | awk -F': *' '/Type \(Bundle\)/ {print $2}')"
  if [[ -n "$fs" ]] && [[ "$fs" != apfs ]]; then
    log "warning: $work is $fs, not APFS. Re-runs rebuild everything. See docs/cef-codecs.md."
  fi
}

# Keeps depot_tools, vpython, CIPD and git caches on the work disk, off the home disk.
setup_env() {
  export PATH="$depot_tools:$PATH"
  export DEPOT_TOOLS_UPDATE=0
  export DEPOT_TOOLS_METRICS=0
  export XDG_CACHE_HOME="$work/cache"
  export VPYTHON_VIRTUALENV_ROOT="$work/cache/vpython-root"
  export CIPD_CACHE_DIR="$work/cache/cipd"
  export GIT_CACHE_PATH="$work/cache/git"
  export PYTHONPYCACHEPREFIX="$work/cache/pycache"
  # Siso writes its logs, about 1 GB a build, to TMPDIR.
  export TMPDIR="$work/tmp"
  mkdir -p "$TMPDIR"
  export GN_DEFINES="$gn_defines"
  export GN_OUT_CONFIGS="$release_config"
  export CEF_ARCHIVE_FORMAT=tar.bz2
  mkdir -p "$XDG_CACHE_HOME" "$CIPD_CACHE_DIR" "$GIT_CACHE_PATH" "$PYTHONPYCACHEPREFIX"
}

# CEF's automate-git.py at the pinned commit. It reads the Chromium tag and the
# depot_tools commit from CEF's CHROMIUM_BUILD_COMPATIBILITY.txt.
fetch_automate() {
  local url="https://raw.githubusercontent.com/chromiumembedded/cef/$cef_commit/tools/automate/automate-git.py"
  if [[ ! -s "$tools/automate-git-$cef_commit.py" ]]; then
    curl -fsSL "$url" -o "$tools/automate-git-$cef_commit.py.part"
    mv "$tools/automate-git-$cef_commit.py.part" "$tools/automate-git-$cef_commit.py"
  fi
}

# Whether the checkout is the Chromium this build names.
chromium_is_pinned() {
  [[ -z "$chromium_version" ]] \
    || [[ "$(sed 's/.*=//' "$src/chrome/VERSION" 2>/dev/null | paste -sd. -)" == "$chromium_version" ]]
}

phase_sync() {
  # gclient sync on the same commit resets every file CEF and we patch, and the next
  # build recompiles all that includes them. Skip it when nothing moved.
  if [[ "${CEF_CODECS_FORCE_SYNC:-0}" != 1 ]] && [[ -d "$src/cef" ]] \
    && [[ "$(git -C "$src/cef" rev-parse HEAD 2>/dev/null)" == "$cef_commit" ]] \
    && [[ -f "$work/.done-sync" ]] && chromium_is_pinned; then
    log "CEF already at ${cef_commit:0:7}, skipping gclient sync (CEF_CODECS_FORCE_SYNC=1 runs it)"
    apply_patches
    return 0
  fi
  # automate-git moves CEF to the new commit before gclient sync, so a sync that dies
  # partway must not leave the old stamp to skip the next run.
  rm -f "$work/.done-sync" "$work/gen-inputs.txt"
  rm -rf "$work/patches-in-tree"
  fetch_automate
  # --no-build and --no-distrib: this phase only syncs and patches. The later phases
  # run gn, ninja and make_distrib themselves, so we control parallelism and resume.
  # Re-runs fetch only what changed. A new CEF commit on the same branch is a small
  # update, and a new Chromium tag a bigger one.
  # --force-update: with --no-chromium-history a checkout cannot move to a new
  # Chromium tag, so on a CEF branch bump automate-git deletes it and checks the new
  # tag out from the git cache. Without the flag it stops instead. On the same tag it
  # only re-runs gclient sync, which resets the tree, and our patches go back on below.
  local synced=1
  python3 "$tools/automate-git-$cef_commit.py" \
    --download-dir="$download_dir" \
    --depot-tools-dir="$depot_tools" \
    --branch="$cef_branch" \
    --checkout="$cef_commit" \
    ${chromium_version:+--chromium-checkout="refs/tags/$chromium_version"} \
    --no-chromium-history \
    --with-pgo-profiles \
    --arm64-build \
    --no-debug-build \
    --force-update \
    --no-build \
    --no-distrib \
    2>&1 | tee "$logs/sync.log" || synced=0
  if [[ "$synced" == 0 ]]; then
    # The one failure to go on from: every source is there, and only CEF's patches miss.
    [[ -f "$(cef_patch_fixes)" ]] && grep -qF 'FAILED PATCHES' "$logs/sync.log" \
      || die "the sync failed. See $logs/sync.log."
  fi
  [[ -d "$src/cef" ]] || die "sync left no $src/cef"
  local head
  head="$(git -C "$src/cef" rev-parse HEAD)"
  [[ "$head" == "$cef_commit" ]] || die "CEF is at $head, expected $cef_commit"
  chromium_is_pinned || die "the checkout is not Chromium $chromium_version"
  fix_cef_patches
  apply_patches
}

# Our changes to CEF's own patch files, for a Chromium newer than the one they were
# written for. No file when they all apply.
cef_patch_fixes() {
  echo "$patches/cef-own/$chromium_version.patch"
}

# Puts CEF's patches on again with those changes. patch_updater.py takes its patches off
# each file first, and fails if any does not apply, so nothing is left half patched.
fix_cef_patches() {
  local fixes
  fixes="$(cd "$patches" && pwd)/cef-own/$chromium_version.patch"
  [[ -f "$fixes" ]] || return 0
  git -C "$src/cef" checkout -- patch/patches
  git -C "$src/cef" apply "$fixes" || die "$fixes does not apply to CEF $cef_version"
  (cd "$src/cef" && python3 tools/patch_updater.py) 2>&1 | tee "$logs/cef-patches.log" \
    || die "a CEF patch does not apply to Chromium $chromium_version. See $logs/cef-patches.log."
  log "CEF's own patches applied with the fixes for Chromium $chromium_version"
}

# Reverses the patches an earlier build left in the tree that this build's folder does not
# have, from the last down. Without this they would end up in the framework unlisted.
take_off_old_patches() {
  local kept="$work/patches-in-tree" old sum
  [[ -d "$kept" ]] || return 0
  find "$kept" -name '*.patch' | sort -r | while IFS= read -r old; do
    sum="$(shasum -a 256 < "$old")"
    if shasum -a 256 "$patches"/*.patch | grep -F "${sum%% *}" >/dev/null; then
      continue
    fi
    if git -C "$src" apply --reverse --check "$old" 2>/dev/null; then
      git -C "$src" apply --reverse "$old"
      log "patch $(basename "$old"): taken off, not in $patches"
    elif ! git -C "$src" apply --check "$old" 2>/dev/null; then
      die "patch $(basename "$old") from an earlier build is in the tree and does not reverse. Take it off by hand with $old."
    fi
  done
}

# Applies cef-patches/*.patch to the Chromium tree, after CEF's own. A patch already
# applied is skipped, so re-runs are safe. One that applies neither way stops the
# build here, before hours of compiling. After a CEF bump, refresh it by hand.
apply_patches() {
  [[ -d "$patches" ]] || die "no patches folder at $patches. Copy cef-patches/ next to the script."
  local list
  list=("$(cd "$patches" && pwd)"/*.patch)
  [[ -e "${list[0]}" ]] || die "no patches in $patches"
  take_off_old_patches
  # A later patch can edit lines an earlier one added, so the earlier one only reverses
  # once the later is off. Work out which are applied on copies of the files they
  # touch, taking them off from the last down, so the tree and its file times stay.
  local scratch rel i
  scratch="$(mktemp -d "${TMPDIR:-/tmp}/cef-patches.XXXXXX")"
  for i in "${!list[@]}"; do
    git apply --numstat "${list[i]}" | cut -f3
  done | sort -u | while IFS= read -r rel; do
    if [[ -e "$src/$rel" ]]; then
      mkdir -p "$scratch/$(dirname "$rel")"
      cp -p "$src/$rel" "$scratch/$rel"
    fi
  done
  local applied=()
  for (( i = ${#list[@]} - 1; i >= 0; i-- )); do
    if (cd "$scratch" && git apply --reverse --check "${list[i]}" 2>/dev/null); then
      (cd "$scratch" && git apply --reverse "${list[i]}")
      applied[i]=1
    fi
  done
  rm -rf "$scratch"
  local patch name
  for i in "${!list[@]}"; do
    patch="${list[i]}"
    name="$(basename "$patch")"
    if [[ "${applied[i]:-}" == 1 ]]; then
      log "patch $name: already applied"
    elif git -C "$src" apply --check "$patch" 2>/dev/null; then
      git -C "$src" apply "$patch"
      log "patch $name: applied"
    else
      git -C "$src" apply --check "$patch" 2>&1 | sed 's/^/  /' >&2 || true
      die "patch $name does not apply to this Chromium. Refresh it for the new CEF."
    fi
  done
  (cd "$patches" && shasum -a 256 ./*.patch) > "$work/patches-in-tree.txt"
  # Copies, so the next build can take off the ones it does not have.
  rm -rf "$work/patches-in-tree"
  mkdir -p "$work/patches-in-tree"
  cp "${list[@]}" "$work/patches-in-tree/"
}

# Puts the checksums of the patches a framework was built with inside it, so they
# travel into the app. sign-macos.sh reads them before it gives an app the Keychain.
stamp_patches() {
  [[ -s "$work/patches-built.txt" ]] \
    || die "no record of the patches in this build. Run again with --from gen."
  cp "$work/patches-built.txt" "$1/Resources/tandem-patches.txt"
}

# DEPOT_TOOLS_UPDATE=0 also skips depot_tools' own Python setup, which gn and
# autoninja need. Run it once by hand.
bootstrap_depot_tools() {
  if [[ ! -f "$depot_tools/python3_bin_reldir.txt" ]]; then
    log "bootstrapping depot_tools"
    "$depot_tools/ensure_bootstrap"
  fi
}

phase_gen() {
  [[ -d "$src/cef" ]] || die "no checkout at $src. Run the sync phase first."
  apply_patches
  bootstrap_depot_tools
  # gclient_hook.py translates CEF's API, applies CEF's patches (skipping ones already
  # applied) and runs gn gen for each config in GN_OUT_CONFIGS. It took 7 minutes with a
  # cold disk cache, and a new build.ninja reruns steps that depend on it. siso never
  # translates the API or applies CEF's patches, so a patch of ours to either runs it.
  local inputs="$cef_commit $GN_DEFINES"
  if [[ "${CEF_CODECS_FORCE_GEN:-0}" != 1 ]] && [[ -f "$src/out/$release_config/build.ninja" ]] \
    && ! grep -qE '^\+\+\+ b/cef/(include|patch)/' "$patches"/*.patch \
    && [[ "$(cat "$work/gen-inputs.txt" 2>/dev/null)" == "$inputs" ]]; then
    log "CEF commit and GN_DEFINES unchanged, skipping gn gen (CEF_CODECS_FORCE_GEN=1 runs it)"
  else
    rm -f "$work/gen-inputs.txt"
    (cd "$src/cef" && python3 tools/gclient_hook.py) 2>&1 | tee "$logs/gen.log"
    [[ -f "$src/out/$release_config/args.gn" ]] || die "gn gen wrote no $release_config/args.gn"
    printf '%s\n' "$inputs" > "$work/gen-inputs.txt"
  fi
  if [[ "$dev" == 1 ]]; then
    gen_dev
  fi
  log "args.gn:"
  sed 's/^/  /' "$src/out/$out_config/args.gn"
}

# The development out dir: the args CEF worked out for the release, with
# dev_gn_defines on top. gn gen leaves the files alone when the args have not changed.
gen_dev() {
  local dir="$src/out/$out_config" args kv
  args="$(grep -vE "^($(echo "$dev_gn_defines" | sed -E 's/=[^ ]*//g; s/ /|/g')) *=" \
    "$src/out/$release_config/args.gn")"
  for kv in $dev_gn_defines; do
    args+=$'\n'"$kv"
  done
  mkdir -p "$dir"
  if [[ ! -f "$dir/args.gn" ]] || [[ "$(cat "$dir/args.gn")" != "$args" ]]; then
    printf '%s\n' "$args" > "$dir/args.gn"
  fi
  (cd "$src" && gn gen "out/$out_config") 2>&1 | tee -a "$logs/gen.log"
}

# On a first build of an out dir, compiles the files our patches touch before the rest,
# so a patch that no longer compiles stops the build in minutes, not near its end. Nothing
# is built twice. Files under cef/ are left out: they need Chromium's packed resources,
# which come late in the build, so checking them first would check nothing early.
check_patched_files() {
  [[ ! -d "$(framework_dir)" ]] || return 0
  local list objects=() object
  list="$(mktemp "${TMPDIR:-/tmp}/cef-patched.XXXXXX")"
  local patch
  for patch in "$patches"/*.patch; do
    git apply --numstat "$patch" | cut -f3
  done | sort -u | grep -E '\.(cc|cpp|c|mm)$' | grep -vE '^cef/|_unittest\.' \
    | sed 's#^# ../../#' > "$list" || true
  if [[ -s "$list" ]]; then
    while IFS= read -r object; do
      objects+=("$object")
    done < <(cd "$src/out/$out_config" && grep -rhF --include='*.ninja' -f "$list" obj \
      | sed -nE 's/^build (obj\/[^ :]+\.o): .*/\1/p' | sort -u)
  fi
  rm -f "$list"
  if [[ ${#objects[@]} -eq 0 ]]; then
    log "no patched files to compile first"
    return 0
  fi
  log "compiling the ${#objects[@]} patched files first"
  # -k 0 goes on after a failure, so one run names every broken patch.
  (cd "$src" && autoninja -k 0 -j "$jobs" -C "out/$out_config" "${objects[@]}") 2>&1 \
    | tee "$logs/patched.log" \
    || die "a patched file does not compile. See $logs/patched.log."
}

phase_build() {
  [[ -f "$src/out/$out_config/args.gn" ]] || die "no $out_config. Run the gen phase first."
  bootstrap_depot_tools
  check_patched_files
  # autoninja hands -j to siso or ninja.
  (cd "$src" && autoninja -j "$jobs" -C "out/$out_config" "$target") 2>&1 \
    | tee "$logs/build.log"
  cp "$work/patches-in-tree.txt" "$work/patches-built.txt"
}

framework_dir() {
  printf '%s' "$src/out/$out_config/Chromium Embedded Framework.framework"
}

phase_distrib() {
  if [[ "$archive_needed" == 0 ]]; then
    log "no archive needed, the headers of CEF $cef_version are at $release_tree"
    return 0
  fi
  [[ -d "$(framework_dir)" ]] || die "no built framework. Run the build phase first."
  # make_distrib.py takes the framework out of cefclient.app, which a build of only the
  # framework leaves behind.
  local name="Chromium Embedded Framework"
  cmp -s "$(framework_dir)/$name" "$src/out/$out_config/cefclient.app/Contents/Frameworks/$name.framework/$name" \
    || die "cefclient.app is missing or older than the framework. Run --from build with CEF_CODECS_ARCHIVE=1."
  rm -rf "$artifacts"
  mkdir -p "$artifacts"
  (cd "$src/cef/tools" && python3 make_distrib.py \
    --output-dir="$artifacts" \
    --ninja-build \
    --arm64-build \
    --minimal \
    --allow-partial \
    --no-sandbox \
    --no-symbols \
    --no-docs) 2>&1 | tee "$logs/distrib.log"
  local archive
  archive="$(find "$artifacts" -maxdepth 1 -name 'cef_binary_*_macosarm64_minimal.tar.bz2' | head -n 1)"
  [[ -n "$archive" ]] || die "make_distrib wrote no minimal archive in $artifacts"
  local sha256
  sha256="$(shasum -a 256 "$archive" | awk '{print $1}')"
  printf '%s  %s\n' "$sha256" "$(basename "$archive")" > "$archive.sha256"
  log "archive $archive"
  log "sha256 $sha256"
}

# Lays the archive out the way cef-dll-sys finds it:
# $CEF_PATH/<cef version>/cef_macos_aarch64, with an archive.json naming the archive.
phase_install() {
  if [[ "$archive_needed" == 0 ]]; then
    install_framework
    return 0
  fi
  local archive
  archive="$(find "$artifacts" -maxdepth 1 -name 'cef_binary_*_macosarm64_minimal.tar.bz2' | head -n 1)"
  [[ -n "$archive" ]] || die "no archive in $artifacts. Run the distrib phase first."
  local name base
  name="$(basename "$archive")"
  base="${name%.tar.bz2}"
  local built="${name#cef_binary_}"
  built="${built%%+*}"
  [[ "$built" == "$cef_version" ]] || die "built CEF $built, expected $cef_version"

  local versioned="$install_root/$cef_rs_version"
  local dest="$versioned/cef_macos_aarch64"
  local staging="$versioned/.staging"
  rm -rf "$staging"
  mkdir -p "$staging"
  tar -xjf "$archive" -C "$staging"
  [[ -d "$staging/$base" ]] || die "archive did not hold $base/"
  local need
  for need in "Release/Chromium Embedded Framework.framework" cmake include libcef_dll CMakeLists.txt; do
    [[ -e "$staging/$base/$need" ]] || die "archive is missing $need"
  done

  # cef-dll-sys wants the framework at the top, as download-cef lays it out.
  local tree="$staging/tree"
  mkdir -p "$tree"
  mv "$staging/$base/Release/Chromium Embedded Framework.framework" "$tree/"
  local entry
  for entry in cmake include libcef_dll CMakeLists.txt CREDITS.html; do
    if [[ -e "$staging/$base/$entry" ]]; then
      mv "$staging/$base/$entry" "$tree/"
    fi
  done
  local sha1
  sha1="$(shasum -a 1 "$archive" | awk '{print $1}')"
  # download-cef reads the version from this name and refuses one newer than cef-dll-sys,
  # so it carries the cef-rs version. include/cef_version.h has the real one.
  cat > "$tree/archive.json" <<JSON
{
  "type": "minimal",
  "name": "${name/#cef_binary_$cef_version/cef_binary_$cef_rs_version}",
  "sha1": "$sha1"
}
JSON
  # The bundle script checks for this, so the official download, which cef-dll-sys
  # fetches into an empty CEF_PATH, is never taken for ours.
  printf 'CEF %s built with %s\n' "$cef_version" "$gn_defines" > "$tree/tandem-codecs.txt"
  stamp_patches "$tree/Chromium Embedded Framework.framework"
  rm -rf "$dest"
  mv "$tree" "$dest"
  rm -rf "$staging"
  keep_symbols "$dest/Chromium Embedded Framework.framework/Chromium Embedded Framework"

  local plist="$dest/Chromium Embedded Framework.framework/Resources/Info.plist"
  log "installed $dest"
  log "framework version $(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$plist" 2>/dev/null || echo unknown)"
  log "dev builds use it through the justfile's CEF_PATH. Run just bundle-shell."
}

# Keeps the unstripped framework of the install on the work disk, by UUID, so a crash
# report from a build that shipped it can be symbolicated with `atos` after the out
# dir is rebuilt. symbol_level=0 still keeps every function name. See "Symbolicating
# crashes" in docs/cef-codecs.md.
keep_symbols() {
  local shipped="$1"
  local unstripped="$src/out/$release_config/Chromium Embedded Framework.unstripped"
  [[ -f "$unstripped" ]] || { log "no unstripped framework to keep"; return 0; }
  local uuid
  uuid="$(dwarfdump --uuid "$shipped" | awk '{print $2}')"
  # ld gives the unstripped and stripped files one UUID. A mismatch means the out
  # dir moved on since the archive was made.
  if [[ "$(dwarfdump --uuid "$unstripped" | awk '{print $2}')" != "$uuid" ]]; then
    log "the unstripped framework is from another build. symbols not kept"
    return 0
  fi
  local keep="$work/symbols/$uuid"
  mkdir -p "$keep"
  cp "$unstripped" "$keep/Chromium Embedded Framework"
  log "kept symbols in $keep"
}

# Installs the framework straight from the out dir, next to the headers, wrapper sources
# and CMake files of the release install, which our patches never change. It is the same
# framework the archive would hold. The new tree is swapped in whole, and unchanged
# files keep their times, so cargo rebuilds only for what changed.
install_framework() {
  local built
  built="$(framework_dir)/Versions/A"
  local versioned="$install_root/$cef_rs_version"
  local dest="$versioned/cef_macos_aarch64"
  local staging="$versioned/.staging"
  [[ -f "$release_tree/archive.json" ]] \
    || die "no release install at $release_tree for the headers. Build the release once first."
  [[ -f "$built/Chromium Embedded Framework" ]] || die "no built framework. Run the build phase first."
  rm -rf "$staging"
  mkdir -p "$staging/Chromium Embedded Framework.framework"
  rsync -a --exclude "/Chromium Embedded Framework.framework" --exclude /tandem-codecs.txt \
    "$release_tree/" "$staging/"
  rsync -a "$built/" "$staging/Chromium Embedded Framework.framework/"
  stamp_patches "$staging/Chromium Embedded Framework.framework"
  if [[ "$dev" == 1 ]]; then
    # The release scripts refuse a framework whose marker says development build.
    printf 'CEF %s development build, not for release, built with %s\n' "$cef_version" \
      "$(grep -v '^#' "$src/out/$out_config/args.gn" | tr '\n' ' ')" > "$staging/tandem-codecs.txt"
  else
    printf 'CEF %s built with %s\n' "$cef_version" "$gn_defines" > "$staging/tandem-codecs.txt"
  fi
  rm -rf "$dest"
  mv "$staging" "$dest"
  if [[ "$dev" == 0 ]]; then
    keep_symbols "$dest/Chromium Embedded Framework.framework/Chromium Embedded Framework"
  fi
  log "installed $dest"
  log "build tandem against it with CEF_PATH=$install_root just bundle-shell"
}

check_host
setup_env
log "CEF $cef_version, branch $cef_branch, commit ${cef_commit:0:7}, $jobs jobs, out/$out_config, target $target"
log "GN_DEFINES=$GN_DEFINES"
for phase in "${phases[@]}"; do
  run_phase "$phase"
done
log "all done"
