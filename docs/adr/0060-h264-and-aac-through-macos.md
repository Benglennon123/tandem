# 0060. H.264 and AAC through macOS

- Status: accepted
- Date: 2026-12-05
- Supersedes: the licensing part of ADR 0030

## Context

ADR 0030 built CEF ourselves with `proprietary_codecs=true ffmpeg_branding=Chrome`, so Twitch, X, Reddit, TikTok, Vimeo and plain H.264 `.mp4` play. That build ships FFmpeg's H.264 and AAC decoders, and Cisco's OpenH264 for WebRTC. Those are patented. So releases kept the official CEF download, which plays none of those sites.

Firefox and Safari solve this on a Mac without shipping a patented decoder of their own. They hand H.264 and AAC to macOS, which is licensed for them. Firefox does it through VideoToolbox and AudioToolbox.

Chromium can do the same with a small change. [Apple decoders](../research/apple-decoders.md) has the research:

- On a Mac, H.264 already decodes in the GPU process through `VideoToolboxVideoDecoder`. FFmpeg is only its fallback.
- AAC decodes through FFmpeg, except xHE-AAC, which already goes to `AudioToolboxAudioDecoder`.
- `media/BUILD.gn` refuses `proprietary_codecs` with the `Chromium` FFmpeg config. The CEF maintainer patched that out in [CEF issue 3559](https://github.com/chromiumembedded/cef/issues/3559) and found H.264 plays through the OS.

The human decided on 2026-12-05. The goal is that if a video plays in Safari, it plays in tandem.

## Decision

tandem ships no patented decoder of its own. It decodes H.264 and AAC only through macOS frameworks, the Firefox model.

- **GN args.** `build-cef-codecs.sh` builds with `proprietary_codecs=true ffmpeg_branding="Chromium" media_use_openh264=false`. `proprietary_codecs` turns on Chromium's MP4, ADTS and MPEG-2 TS parsers and the OS decoder paths. The `Chromium` config leaves FFmpeg's H.264 and AAC decoders and parsers out. `media_use_openh264=false` leaves out OpenH264 and WebRTC's FFmpeg H.264 decoder.
- **A small Chromium patch.** This is an exception to keeping Chromium unpatched. It is for correctness, not speed. The patches are in `scripts/release/cef-patches/`, each with a note, and the build script applies them after CEF's own:
  1. Drop the `media/BUILD.gn` assert.
  2. Decode every AAC profile through AudioToolbox, not only xHE-AAC. HE-AAC and HE-AAC v2 decode at full rate. ADTS headers are stripped first. The GPU process advertises plain AAC.
  3. Let FFmpeg demux AAC it cannot decode, for `<video src="x.mp4">`, as Chromium already does for AC3.
  4. Let VideoToolbox use Apple's software H.264 decoder for streams the hardware rejects, such as video under 64 pixels, as Chromium already does for HEVC.
- **Releases ship this build.** `release-macos.sh` builds against it and refuses any CEF without its marker: the official download, or an older build of ours with FFmpeg's decoders. `sources.sh` still refuses an FFmpeg config that decodes H.264, HEVC or AAC, and now also refuses a framework not built this way.
- **Dev builds use it too.** It is the one build, so what we test is what ships.
- **Upstream.** Offer the patch to CEF issue 3559 or to Chromium, as a "platform AAC" option to match `enable_platform_hevc`. Then we stop carrying it.

## Consequences

Easier:

- Releases play H.264 and AAC sites, with no FFmpeg H.264 or AAC decoder and no OpenH264 in the app.
- The licensing paperwork stays as it is for FFmpeg. Its config is the `Chromium` one again, and the source to offer is the CEF commit, the Chromium tag, the build script and its patches.

Harder:

- We carry about 100 lines of Chromium patch. On a cef-rs bump, a patch that no longer applies stops the build at the sync phase, before hours of compiling, and must be refreshed by hand.
- H.264 needs the GPU process. With `--disable-accelerated-video-decode`, a GPU blocklist entry or a GPU process that keeps crashing, H.264 does not play. Chrome would fall back to FFmpeg. Safari and Firefox share this dependency on macOS.
- Profiles VideoToolbox does not take do not play: H.264 High 10, 4:2:2 and 4:4:4. They are rare on the web. Safari does not play them either.
- A raw `.aac` file in a plain `<audio>` element does not play, since FFmpeg's ADTS demuxer is in the `Chrome` config only. AAC in MP4, and ADTS through Media Source, play.
- WebCodecs and WebRTC H.264 work only through VideoToolbox. `VideoDecoder.isConfigSupported` with `hardwareAcceleration: "prefer-software"` says no for H.264.
- Whether calling the OS decoders fully settles the patent question for a free app is a legal question. The human chose the Firefox model, as Firefox and Safari ship it, without a lawyer. [Apple decoders](../research/apple-decoders.md) lists the questions.
