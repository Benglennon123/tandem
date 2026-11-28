#!/usr/bin/env bash
# Redraws the hero screenshot: the real chrome from `just snapshot --demo site`, with an
# article drawn into the page area, since snapshots have no web content. Needs Pillow.
# Run from the repo root or site/. Writes site/src/assets/screens/hero-{light,dark}.png.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
python3 "$here/icons.py" "$tmp"
for mode in light dark; do
  (cd "$repo" && just snapshot "$tmp/$mode.png" --demo site --icons "$tmp" "--$mode")
  python3 "$here/page.py" "$tmp/$mode.png" "$mode" "$repo/site/src/assets/screens/hero-$mode.png"
done
