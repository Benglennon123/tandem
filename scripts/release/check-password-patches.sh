#!/usr/bin/env bash
# Fails unless an app's CEF was built with the password patches, 0012 to 0014, as they
# are in this checkout. build-cef-codecs.sh writes each patch's checksum into the
# framework. See ADR 0073.
#
# Usage: scripts/release/check-password-patches.sh <app>
set -euo pipefail

app="${1:?usage: scripts/release/check-password-patches.sh <app>}"
patches="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/cef-patches"
stamp="$(find "$app/Contents/Frameworks/Chromium Embedded Framework.framework" \
  -name tandem-patches.txt -type f 2>/dev/null | head -n 1)"
for number in 0012 0013 0014; do
  patch="$(find "$patches" -name "$number-*.patch" | head -n 1)"
  [[ -n "$patch" ]] || { echo "no CEF patch $number in $patches" >&2; exit 1; }
  sum="$(shasum -a 256 "$patch" | awk '{print $1}')"
  if [[ -z "$stamp" ]] || ! grep -qF "$sum  ./$(basename "$patch")" "$stamp"; then
    echo "this app's CEF was not built with $(basename "$patch") as it is here." >&2
    echo "Run just build-cef-codecs --from gen, then bundle again. See docs/cef-codecs.md." >&2
    exit 1
  fi
done
