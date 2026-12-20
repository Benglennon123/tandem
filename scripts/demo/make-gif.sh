#!/usr/bin/env bash
# Turns a screen recording of the demo into README assets: a looping GIF and an MP4.
#
#   scripts/demo/make-gif.sh <recording.mov> [--width 900] [--fps 12] [--start S] [--end S] [--out DIR]
#
# Writes <out>/demo.gif (a palette made from the clip itself, no dithering noise on
# flat paper) and <out>/demo.mp4 (H.264, no audio, plays inline on GitHub).
# --start and --end trim the clip, in seconds. --out defaults to docs/readme.
set -euo pipefail

[[ $# -ge 1 ]] || { sed -n '2,8p' "$0"; exit 2; }
src=$1
shift
width=900
fps=12
start=0
end=""
out=$(git rev-parse --show-toplevel)/docs/readme
while [[ $# -gt 0 ]]; do
  case "$1" in
    --width) width="$2"; shift 2 ;;
    --fps) fps="$2"; shift 2 ;;
    --start) start="$2"; shift 2 ;;
    --end) end="$2"; shift 2 ;;
    --out) out="$2"; shift 2 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
[[ -f "$src" ]] || { echo "no recording at $src" >&2; exit 2; }
command -v ffmpeg >/dev/null || { echo "needs ffmpeg: brew install ffmpeg" >&2; exit 2; }
mkdir -p "$out"

trim=(-ss "$start")
[[ -n "$end" ]] && trim+=(-to "$end")
scale="fps=$fps,scale=$width:-2:flags=lanczos"

ffmpeg -v error -y "${trim[@]}" -i "$src" \
  -vf "$scale,split[a][b];[a]palettegen=max_colors=128:stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle" \
  -loop 0 "$out/demo.gif"
ffmpeg -v error -y "${trim[@]}" -i "$src" -an \
  -vf "$scale" -c:v libx264 -preset slow -crf 26 -pix_fmt yuv420p -movflags +faststart \
  "$out/demo.mp4"

ls -lh "$out/demo.gif" "$out/demo.mp4" | awk '{print $5, $NF}'
