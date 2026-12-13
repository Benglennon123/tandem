#!/usr/bin/env bash
# Captures the real pages the hero's tabs show, into pages/. Needs Google Chrome, which runs
# headless and never shows a window, and the site's dev server for the tandem page:
# `pnpm dev --port 4327`. Run it by hand when the pages should change, then make.sh.
# Claude's page, pages/table.webp, is taken by hand: OpenTable turns headless Chrome away.
# In a real browser at 700 x 800 CSS pixels and 2x, go from a search to a 19:30 table for
# two, choose the standard booking, and shoot the details page with "Complete booking".
# Sites guess where you are from your network. Check every shot for anything personal
# before you commit it.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="$here/pages"; mkdir -p "$out"
tmp="$(mktemp -d)"
chrome="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
"$chrome" --headless=new --disable-gpu --hide-scrollbars --remote-debugging-port=9333 \
  --user-data-dir="$tmp" about:blank >/dev/null 2>&1 &
pid=$!
trap 'kill $pid; wait $pid 2>/dev/null; rm -rf "$tmp"' EXIT
until curl -s http://127.0.0.1:9333/json/version >/dev/null; do :; done
cap() { node "$here/capture.mjs" 9333 "$@"; }
# You, on the tandem site: the hero's mirror, one level deep.
notoolbar="document.querySelector('astro-dev-toolbar')?.remove()"
cap http://localhost:4327/ "$tmp/tandem-light.png" 1032 804 light "$notoolbar"
cap http://localhost:4327/ "$tmp/tandem-dark.png" 1032 804 dark "$notoolbar"
# You again, on Hacker News, tall enough to scroll.
cap https://news.ycombinator.com/ "$tmp/news.png" 1032 2400 light
# The browser section's everyday window: tandem's own repo on GitHub, signed out, in
# GitHub's light and dark themes so the page matches the window around it.
repo=https://github.com/Benglennon123/tandem
cap "$repo" "$tmp/page-light.png" 1032 804 light
cap "$repo" "$tmp/page-dark.png" 1032 804 dark
for f in "$tmp"/*.png; do
  python3 -c "import sys; from PIL import Image; Image.open(sys.argv[1]).save(sys.argv[2], quality=90)" "$f" "$out/$(basename "${f%.png}").webp"
done
