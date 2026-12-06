#!/usr/bin/env bash
# Writes the open source licenses the app ships with into a folder, for the bundle's
# Contents/Resources/licenses. Settings, Updates opens its index.html. See
# docs/licenses.md.
#
# The Rust crates come from cargo-about, run on every shipped binary, with the
# accepted licenses in about.toml. A crate under any other license fails the build.
# Installs cargo-about on first use.
#
# Usage: scripts/release/licenses.sh OUT_DIR CEF_DIR [SPARKLE_DIR]
#        scripts/release/licenses.sh --check
#   CEF_DIR      the CEF distribution, the folder holding CREDITS.html
#   SPARKLE_DIR  Sparkle's release folder, when the bundle embeds Sparkle
# --check only checks every crate's license against about.toml, for `just ci`.
# TANDEM_LICENSES_RUST=0 skips the Rust crates, for quick debug bundles.
set -euo pipefail

usage="usage: licenses.sh OUT_DIR CEF_DIR [SPARKLE_DIR] | --check"
here="$(cd "$(dirname "$0")" && pwd)"
static="apps/tandem-shell/bundle/licenses"

# Checks the Rust crates of every shipped binary against about.toml, and leaves each
# binary's JSON report in $work. Prints cargo-about's log only when it fails.
rust_reports() {
  if ! cargo about --version >/dev/null 2>&1; then
    echo "licenses: installing cargo-about (once)" >&2
    cargo install cargo-about --locked --features cli --quiet
  fi
  local name
  # Each line is one shipped binary, with the features the bundle builds it with.
  while read -r name manifest features; do
    if ! cargo about generate --fail --locked --format json -c about.toml \
      -m "$manifest" ${features:+--features "$features"} \
      -o "$work/$name.json" 2>"$work/$name.log"; then
      cat "$work/$name.log" >&2
      echo "licenses: cargo-about failed for $name. A crate's license is not in about.toml," >&2
      echo "or its text is missing. See docs/licenses.md before you allow one." >&2
      exit 1
    fi
  done <<'BINARIES'
tandem-shell apps/tandem-shell/Cargo.toml cef
tandem-mcp apps/tandem-mcp-stdio/Cargo.toml
BINARIES
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

if [[ "${1:-}" == "--check" ]]; then
  rust_reports
  exit 0
fi

out="${1:?$usage}"
cef_dir="${2:?$usage}"
sparkle_dir="${3:-}"

rm -rf "$out"
mkdir -p "$out"
cp LICENSE "$out/LICENSE.txt"
cp NOTICE "$out/NOTICE.txt"
cp "$static/cef.txt" "$static/v8.txt" "$static/easylist.txt" "$static/lgpl-2.1.txt" "$out/"
cp apps/tandem-shell/bundle/Fonts/OFL-geist.txt "$out/fonts.txt"

# Chromium's credits, which CEF's distribution carries: the about:credits page.
if [[ ! -s "$cef_dir/CREDITS.html" ]]; then
  echo "licenses: no CREDITS.html in $cef_dir. The CEF distribution must carry it." >&2
  exit 1
fi
cp "$cef_dir/CREDITS.html" "$out/chromium.html"

# The versions source.html names. CEF's header says which CEF and Chromium these are,
# and Cargo.lock which adblock-rust. Our codec build is marked with tandem-codecs.txt.
cef_header="$cef_dir/include/cef_version.h"
cef_version="$(sed -n 's/^#define CEF_VERSION "\(.*\)"$/\1/p' "$cef_header" 2>/dev/null || true)"
cef_commit="$(sed -n 's/^#define CEF_COMMIT_HASH "\(.*\)"$/\1/p' "$cef_header" 2>/dev/null || true)"
chromium_version="${cef_version##*+chromium-}"
adblock_version="$(awk '/^name = "adblock"$/ { getline; gsub(/version = |"/, ""); print }' Cargo.lock)"
if [[ -z "$cef_version" || -z "$cef_commit" || "$chromium_version" == "$cef_version" || -z "$adblock_version" ]]; then
  echo "licenses: cannot read the CEF, Chromium or adblock-rust version for source.html" >&2
  exit 1
fi
# official: CEF's download. macos: ours, decoding H.264 and AAC through macOS.
# ffmpeg: an older build of ours with FFmpeg's H.264 and AAC decoders, dev only.
cef_build=official
if [[ -e "$cef_dir/tandem-codecs.txt" ]]; then
  cef_build=ffmpeg
  grep -q 'ffmpeg_branding=Chromium' "$cef_dir/tandem-codecs.txt" && cef_build=macos
fi
cat >"$work/source.json" <<JSON
{"cef_version": "$cef_version", "cef_commit": "$cef_commit",
 "chromium_version": "$chromium_version", "adblock_version": "$adblock_version",
 "cef_build": "$cef_build"}
JSON

if [[ -n "$sparkle_dir" ]]; then
  if [[ ! -s "$sparkle_dir/LICENSE" ]]; then
    echo "licenses: no LICENSE in $sparkle_dir" >&2
    exit 1
  fi
  cp "$sparkle_dir/LICENSE" "$out/sparkle.txt"
fi

reports=()
if [[ "${TANDEM_LICENSES_RUST:-1}" != 0 ]]; then
  rust_reports
  # Only cargo-about's reports, one per shipped binary. `source.json` sits in the
  # same folder and is passed on its own.
  reports=("$work"/tandem-*.json)
fi
python3 -I "$here/licenses_page.py" "$out" --source "$work/source.json" ${reports[@]+"${reports[@]}"}
