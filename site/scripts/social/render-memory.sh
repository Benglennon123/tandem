#!/usr/bin/env bash
# Draws the memory share card from src/data/membench.json with headless Chrome, which never
# shows a window. Run `pnpm bench:import` first, then:
#   scripts/social/render-memory.sh [out.png]
# Writes 1200 by 630, the size X, Bluesky and Reddit previews use.
set -euo pipefail
cd "$(dirname "$0")"
chrome="${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}"
data="${MEMBENCH:-../../src/data/membench.json}"
out="${1:-memory-card.png}"
[[ -f "$data" ]] || { echo "no $data, run pnpm bench:import first" >&2; exit 1; }
tmp="$(mktemp -d)"
# The card's fonts load relative to this folder, so the filled-in copy sits here too.
page="$PWD/.memory-card.$$.html"
trap 'rm -rf "$tmp" "$page"' EXIT
# The data goes in just after <body>, ahead of the card's own script.
awk -v data="$data" '{ print } /^<body>$/ { printf "<script>const DATA = "; while ((getline l < data) > 0) print l; print ";</script>" }' memory-card.html > "$page"

"$chrome" --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1 \
  --user-data-dir="$tmp/profile" --window-size=1200,630 --screenshot="$tmp/card.png" \
  "file://$page" >/dev/null 2>&1
mv "$tmp/card.png" "$out"
echo "Wrote $out"
