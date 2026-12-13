#!/usr/bin/env bash
# Redraws the hero's frames: the real chrome from `just snapshot --demo site-*`, one per
# moment of the tour, plus the browser section's everyday window (`site-hero`), with the
# real pages from pages/ drawn in, since snapshots have no web content. capture.sh
# refreshes those pages. Needs Pillow. Run from the repo root or site/. Writes
# site/src/assets/screens/hero-*.webp.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
python3 "$here/icons.py" "$tmp"
for mode in light dark; do
  mkdir -p "$tmp/$mode"
  for step in hero you news asks card working; do
    (cd "$repo" && just snapshot "$tmp/$mode/$step.png" --demo "site-$step" --icons "$tmp" "--$mode")
  done
  python3 "$here/page.py" "$tmp/$mode" "$mode" "$repo/site/src/assets/screens"
done
