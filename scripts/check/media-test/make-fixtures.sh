#!/usr/bin/env bash
# Regenerates the small media files the media test plays. Needs ffmpeg.
# The files are checked in, so the test itself never needs ffmpeg.
set -euo pipefail
cd "$(dirname "$0")/fixtures"

video=(-f lavfi -i "testsrc2=size=160x90:rate=24:duration=3")
audio=(-f lavfi -i "sine=frequency=440:sample_rate=48000:duration=3")
common=(-y -hide_banner -loglevel error)
out=(-map_metadata -1 -fflags +bitexact)

# H.264 and AAC: what most sites serve. Needs proprietary codecs in CEF.
ffmpeg "${common[@]}" "${video[@]}" "${audio[@]}" "${out[@]}" -c:v libx264 -profile:v baseline -pix_fmt yuv420p -b:v 80k \
  -c:a aac -b:a 48k -movflags +faststart h264-aac.mp4
# The same, fragmented, for Media Source Extensions.
ffmpeg "${common[@]}" "${video[@]}" "${audio[@]}" "${out[@]}" -c:v libx264 -profile:v baseline -pix_fmt yuv420p -b:v 80k -g 24 \
  -c:a aac -b:a 48k -movflags frag_keyframe+empty_moov+default_base_moof h264-aac-frag.mp4
ffmpeg "${common[@]}" "${audio[@]}" "${out[@]}" -c:a aac -b:a 48k -movflags +faststart aac.m4a

# What tandem's patch to Chromium decodes through macOS (docs/cef-codecs.md).
# HE-AAC and HE-AAC v2, which FFmpeg cannot encode, through macOS's own encoder.
# Fragmented copies for Media Source.
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
ffmpeg "${common[@]}" -f lavfi -i "sine=frequency=440:sample_rate=44100:duration=3" -ac 2 "$work/tone.wav"
afconvert -f m4af -d aach -b 32000 "$work/tone.wav" "$work/he-aac.m4a"
afconvert -f m4af -d aacp -b 24000 "$work/tone.wav" "$work/he-aac-v2.m4a"
ffmpeg "${common[@]}" -i "$work/he-aac.m4a" "${out[@]}" -c copy -movflags +faststart he-aac.m4a
ffmpeg "${common[@]}" -i "$work/he-aac.m4a" "${out[@]}" -c copy -movflags frag_keyframe+empty_moov+default_base_moof he-aac-frag.mp4
ffmpeg "${common[@]}" -i "$work/he-aac-v2.m4a" "${out[@]}" -c copy -movflags +faststart he-aac-v2.m4a
# AAC in ADTS frames, as audio/aac Media Source and MPEG-2 TS carry it.
ffmpeg "${common[@]}" "${audio[@]}" "${out[@]}" -c:a aac -b:a 48k -f adts aac.adts
# H.264 High, as most sites serve it, and H.264 below the hardware decoder's 64 pixel
# minimum, which only Apple's software decoder plays.
ffmpeg "${common[@]}" -f lavfi -i "testsrc2=size=640x360:rate=24:duration=3" "${out[@]}" -c:v libx264 -profile:v high \
  -pix_fmt yuv420p -b:v 150k -movflags +faststart h264-high.mp4
ffmpeg "${common[@]}" -f lavfi -i "testsrc2=size=32x32:rate=24:duration=3" "${out[@]}" -c:v libx264 -profile:v baseline \
  -pix_fmt yuv420p -b:v 20k -movflags +faststart h264-tiny.mp4

# Open formats that work in every Chromium build.
ffmpeg "${common[@]}" "${video[@]}" "${audio[@]}" "${out[@]}" -c:v libvpx-vp9 -b:v 80k -c:a libopus -b:a 48k vp9-opus.webm
ffmpeg "${common[@]}" "${video[@]}" "${out[@]}" -c:v libsvtav1 -b:v 80k -pix_fmt yuv420p av1.mp4
ffmpeg "${common[@]}" "${audio[@]}" "${out[@]}" -c:a libmp3lame -b:a 48k mp3.mp3
ffmpeg "${common[@]}" "${audio[@]}" "${out[@]}" -c:a flac flac.flac

ls -l
