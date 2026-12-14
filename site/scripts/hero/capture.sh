#!/usr/bin/env bash
# Captures the pages the hero's tabs show, into pages/. Needs Google Chrome, which runs
# headless and never shows a window. Run it by hand when the pages should change, then
# make.sh. Your page is real: review.mjs walks one of tandem's own pull requests on
# GitHub, signed out. Claude's is made up and kept here: onboarding.html, an app on
# localhost. Sites guess where you are from your network. Check every shot of a real
# site for anything personal before you commit it.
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
repo=https://github.com/Benglennon123/tandem
# You, reviewing pull request 509 while it is open: the conversation, its files, one file.
# review.json says where the tab, the file and the scrolling part sit.
for mode in light dark; do
  node "$here/review.mjs" 9333 "$repo/pull/509" "$tmp/review" "$mode"
  for stop in c f j tall hover-tab hover-file; do mv "$tmp/review-$stop.png" "$tmp/review-$stop-$mode.png"; done
done
mv "$tmp/review.json" "$out/review.json"
# Claude, on the last step of an app's onboarding, then with the invites sent.
own() { cap "file://$here/onboarding.html#$1" "$tmp/$2.png" 699 600 light "" 2.6667 600; }
own 0 invite
own 1 sent
# The browser section's everyday window: tandem's repo on GitHub, signed out, in GitHub's
# light and dark themes so the page matches the window around it.
cap "$repo" "$tmp/page-light.png" 1032 804 light
cap "$repo" "$tmp/page-dark.png" 1032 804 dark
for f in "$tmp"/*.png; do
  python3 -c "import sys; from PIL import Image; Image.open(sys.argv[1]).save(sys.argv[2], quality=90)" "$f" "$out/$(basename "${f%.png}").webp"
done
