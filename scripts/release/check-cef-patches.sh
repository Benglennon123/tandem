#!/usr/bin/env bash
# Fails unless a CEF was built with our patches as they are in this checkout.
# build-cef-codecs.sh writes each patch's checksum into the framework. With patch
# numbers, checks only those. Without, checks every patch in cef-patches/, so a
# release never ships a CEF built before a patch landed.
#
# Usage: scripts/release/check-cef-patches.sh <app or CEF distribution> [number...]
set -euo pipefail

dir="${1:?usage: scripts/release/check-cef-patches.sh <app or CEF distribution> [number...]}"
shift
patches="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/cef-patches"
stamp="$(find "$dir" -path '*Chromium Embedded Framework.framework/*' \
  -name tandem-patches.txt -type f 2>/dev/null | head -n 1)"
if [[ $# -eq 0 ]]; then
  list=("$patches"/*.patch)
else
  list=()
  for number in "$@"; do
    patch="$(find "$patches" -name "$number-*.patch" | head -n 1)"
    [[ -n "$patch" ]] || { echo "no CEF patch $number in $patches" >&2; exit 1; }
    list+=("$patch")
  done
fi
for patch in "${list[@]}"; do
  sum="$(shasum -a 256 "$patch" | awk '{print $1}')"
  if [[ -z "$stamp" ]] || ! grep -qF "$sum  ./$(basename "$patch")" "$stamp"; then
    echo "the CEF in $dir was not built with $(basename "$patch") as it is here." >&2
    echo "Run just build-cef-codecs --from gen. See docs/cef-codecs.md." >&2
    exit 1
  fi
done
