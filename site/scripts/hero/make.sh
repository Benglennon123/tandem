#!/usr/bin/env bash
# Redraws the hero's frames: the real chrome from `just snapshot --demo site-*`, one per
# moment of the tour, plus the browser section's everyday window (`site-hero`), with the
# pages from pages/ drawn in, since snapshots have no web content. The tour's window has
# its sidebar folded away (`--compact`), and two more snapshots show it peeking
# (`--peek`). capture.sh refreshes the pages. Needs Pillow. Run from the repo root or
# site/. Writes site/src/assets/screens/hero-*.webp.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
python3 "$here/icons.py" "$tmp"
for mode in light dark; do
  mkdir -p "$tmp/$mode"
  snap() { (cd "$repo" && just snapshot "$tmp/$mode/$1.png" --demo "site-$2" --icons "$tmp" "--$mode" "${@:3}"); }
  snap hero hero
  for step in you card working; do snap "$step" "$step" --compact; done
  snap peek-asks asks --peek
  snap peek-working working --peek
  python3 "$here/page.py" "$tmp/$mode" "$mode" "$repo/site/src/assets/screens"
done
