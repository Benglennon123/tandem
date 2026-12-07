#!/usr/bin/env bash
# Draws the link preview card, the GitHub social preview and the icons from card.html with
# headless Chrome, which never shows a window. Run it after changing the card or the mark:
#   scripts/social/render.sh
# Needs Google Chrome and ImageMagick (for favicon.ico).
set -euo pipefail
cd "$(dirname "$0")"
chrome="${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}"
public=../../public
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

shot() { # kind width height out
  "$chrome" --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1 \
    --default-background-color=00000000 --user-data-dir="$tmp/profile" \
    --window-size="$2,$3" --screenshot="$4" "file://$PWD/card.html?kind=$1" >/dev/null 2>&1
}

shot card 1200 630 "$public/og.png"
shot card 1280 640 github-social-preview.png
# Chrome won't make a window this small, so draw the icons large and scale them down.
shot tile 720 720 "$tmp/tile.png"
magick "$tmp/tile.png" -resize 180x180 "$public/apple-touch-icon.png"
shot small 768 768 "$tmp/small.png"
magick "$tmp/small.png" -define icon:auto-resize=48,32,16 "$public/favicon.ico"
echo "Wrote og.png, apple-touch-icon.png and favicon.ico to public/, and github-social-preview.png here."
