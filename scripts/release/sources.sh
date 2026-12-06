#!/usr/bin/env bash
# Writes the source archives each release carries next to its binaries, so the source
# of the copyleft code in the app downloads from the same place as the app. The app's
# source.html names them. See docs/licenses.md.
#
#   source-ffmpeg-chromium-<chromium>.tar.gz  Chromium's FFmpeg, at the revision the
#                                             Chromium tag's DEPS pins. LGPL 2.1+.
#   source-cef-<cef>.tar.gz                   CEF at the commit of the build shipped.
#   source-cef-patches-<cef>.tar.gz           build-cef-codecs.sh and cef-patches/, how
#                                             tandem built the framework from CEF.
#   source-adblock-<version>.crate            adblock-rust, as crates.io serves it.
#                                             MPL-2.0. Checked against Cargo.lock.
#
# It stops if Chromium's FFmpeg config for this Mac is not LGPL, if a release build
# would ship FFmpeg's H.264 or AAC decoders, or if CEF_DIR is not our build that
# decodes them through macOS (docs/adr/0060-h264-and-aac-through-macos.md).
#
# Usage: scripts/release/sources.sh OUT_DIR CEF_DIR
#   CEF_DIR  the CEF distribution the app was built with, holding include/cef_version.h
# Needs curl and network.
set -euo pipefail

usage="usage: sources.sh OUT_DIR CEF_DIR"
out="${1:?$usage}"
cef_dir="${2:?$usage}"

header="$cef_dir/include/cef_version.h"
cef_version="$(sed -n 's/^#define CEF_VERSION "\(.*\)"$/\1/p' "$header")"
cef_commit="$(sed -n 's/^#define CEF_COMMIT_HASH "\(.*\)"$/\1/p' "$header")"
chromium="${cef_version##*+chromium-}"
if [[ -z "$cef_version" || -z "$cef_commit" || "$chromium" == "$cef_version" ]]; then
  echo "sources: cannot read CEF and Chromium versions from $header" >&2
  exit 1
fi
adblock="$(awk '/^name = "adblock"$/ { getline; gsub(/version = |"/, ""); print }' Cargo.lock)"
adblock_sum="$(awk '/^name = "adblock"$/ { getline; getline; getline; gsub(/checksum = |"/, ""); print }' Cargo.lock)"
if [[ -z "$adblock" || -z "$adblock_sum" ]]; then
  echo "sources: no adblock version and checksum in Cargo.lock" >&2
  exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"

# Chromium's DEPS at the tag names the FFmpeg revision built into this CEF.
curl -fsSL "https://chromium.googlesource.com/chromium/src/+/refs/tags/$chromium/DEPS?format=TEXT" |
  base64 -d >"$work/DEPS"
ffmpeg_rev="$(sed -n "s/^ *'ffmpeg_revision': '\([0-9a-f]\{40\}\)',.*/\1/p" "$work/DEPS")"
if [[ -z "$ffmpeg_rev" ]]; then
  echo "sources: no ffmpeg_revision in Chromium $chromium's DEPS" >&2
  exit 1
fi

ffmpeg="$out/source-ffmpeg-chromium-$chromium.tar.gz"
curl -fsSL -o "$ffmpeg" \
  "https://chromium.googlesource.com/chromium/third_party/ffmpeg/+archive/$ffmpeg_rev.tar.gz"

# The config the official build uses for this Mac: Chromium branding, arm64.
config="chromium/config/Chromium/mac/arm64"
mkdir "$work/ffmpeg"
tar -xzf "$ffmpeg" -C "$work/ffmpeg" COPYING.LGPLv2.1 "$config/config.h" \
  "$config/libavcodec/codec_list.c"
if ! grep -q '^#define FFMPEG_LICENSE "LGPL version 2.1 or later"$' "$work/ffmpeg/$config/config.h"; then
  echo "sources: Chromium's FFmpeg for macOS arm64 is not LGPL 2.1+. See docs/licenses.md." >&2
  exit 1
fi
if grep -Eq 'ff_(h264|hevc|aac)_decoder' "$work/ffmpeg/$config/libavcodec/codec_list.c"; then
  echo "sources: Chromium's FFmpeg config now decodes H.264, HEVC or AAC. See docs/licenses.md." >&2
  exit 1
fi

# The framework is our build, with FFmpeg's Chromium config and no OpenH264. The
# marker records the GN args it was built with.
marker="$cef_dir/tandem-codecs.txt"
if [[ ! -s "$marker" ]] || ! grep -q 'ffmpeg_branding=Chromium' "$marker" \
  || ! grep -q 'media_use_openh264=false' "$marker" \
  || grep -q 'development build' "$marker"; then
  echo "sources: $cef_dir is not our CEF build that decodes H.264 and AAC through macOS." >&2
  echo "sources: run just build-cef-codecs. See docs/cef-codecs.md." >&2
  exit 1
fi
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
tar -czf "$out/source-cef-patches-${cef_version%%+*}.tar.gz" -C "$here" \
  build-cef-codecs.sh cef-patches

curl -fsSL -o "$out/source-cef-${cef_version%%+*}.tar.gz" \
  "https://codeload.github.com/chromiumembedded/cef/tar.gz/$cef_commit"

crate="$out/source-adblock-$adblock.crate"
curl -fsSL -o "$crate" "https://static.crates.io/crates/adblock/adblock-$adblock.crate"
if [[ "$(shasum -a 256 "$crate" | cut -d ' ' -f 1)" != "$adblock_sum" ]]; then
  echo "sources: adblock-$adblock.crate does not match Cargo.lock's checksum" >&2
  exit 1
fi

echo "sources: CEF $cef_version, FFmpeg $ffmpeg_rev, adblock $adblock in $out" >&2
