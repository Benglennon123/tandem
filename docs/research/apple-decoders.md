# H.264 and AAC through Apple's decoders

Research, December 2026. Done since, in [ADR 0062](../adr/0060-h264-and-aac-through-macos.md) and `scripts/release/cef-patches/`, which also strip ADTS headers and decode HE-AAC at full rate. It answers the follow-up in [cef-codecs.md](../cef-codecs.md): can tandem play H.264 and AAC with no patented decoder of its own, by decoding through VideoToolbox and AudioToolbox?

Short answer: yes, with a small Chromium patch. H.264 video needs a one-line patch. AAC audio needs about 40 lines. Whether that clears the patent question is for a lawyer, and the questions to ask are listed at the end.

Everything below was read from Chromium `158.0.8127.89`, the tag CEF 158.0.6 builds, and its FFmpeg at `42a2a7a2`, unless it says otherwise.

## Summary

| | H.264 video | AAC audio |
| --- | --- | --- |
| Apple decoder in Chromium | `VideoToolboxVideoDecoder`, GPU process | `AudioToolboxAudioDecoder`, GPU process, xHE-AAC only |
| Works with FFmpeg's decoder removed | Yes, on hardware | No, needs a patch |
| Patch | Remove one GN assert | Assert, plus about 40 lines in 3 files |
| Falls back to | Nothing. Fails | Not needed. Apple's AAC decoder is software |
| Already shipped this way | Chrome does it for HEVC | Chrome does it for xHE-AAC and AC3 |

## 1. What Chromium already has

### The build flags

- `proprietary_codecs` turns on Chromium's own MP4, ADTS, MPEG-2 TS and HLS parsers for Media Source, the H.264 and AAC entries in `canPlayType` and `isTypeSupported`, and the OS decoder paths. In `media/base/supported_types.cc`, H.264 is reported as supported whenever it is on, whoever decodes it.
- `ffmpeg_branding` picks which checked-in FFmpeg config is built. It is separate from `proprietary_codecs`. Its default follows `is_chrome_branded`, not `proprietary_codecs`.
- `media_use_openh264` (default: on when `proprietary_codecs` is) builds Cisco's OpenH264 encoder for WebCodecs and WebRTC. In Chromium, `rtc_use_h264 = media_use_openh264`, which also builds WebRTC's FFmpeg-backed H.264 software decoder.
- `enable_platform_hevc` and `enable_hevc_parser_and_hw_decoder` are the model to copy. `media_options.gni` says: "Enable HEVC/H265 demuxing. Actual decoding must be provided by the platform."

### What the two FFmpeg configs differ by

The configs for `mac/arm64`, diffed:

| List | Only in `Chrome` | Both |
| --- | --- | --- |
| Decoders | `h264`, `aac` | FLAC, MP3, Vorbis, Opus, PCM |
| Parsers | `h264`, `aac` | FLAC, MPEG audio, Opus, Vorbis, VP9 |
| Demuxers | `aac` (raw ADTS files) | FLAC, Matroska, **`mov` (MP4)**, MP3, Ogg, WAV |

So the official CEF build already ships FFmpeg's MP4 demuxer. `ffmpeg_branding=Chromium` takes out exactly the two decoders, their parsers, and the raw `.aac` demuxer. Nothing else.

### Can `proprietary_codecs=true` go with `ffmpeg_branding=Chromium`?

Not without a patch. `media/BUILD.gn` has:

```gn
if (proprietary_codecs && media_use_ffmpeg) {
  assert(ffmpeg_branding != "Chromium",
         "proprietary codecs and ffmpeg_branding set to Chromium are incompatible")
}
```

The CEF maintainer proposed exactly this setup in [CEF issue 3559](https://github.com/chromiumembedded/cef/issues/3559), "Enable proprietary codecs with OS decoding support only", in August 2023. He patched out that assert and found that "Chromium supports hardware h264 video decoding via OS APIs with minimal changes on Win/Mac", and that "Chromium does not (directly) support AAC audio decoding". The issue is still open, and CEF 158's `patch.cfg` has no such patch, so it would be our patch.

### H.264 through VideoToolbox

The renderer tries video decoders in order (`media/renderers/default_decoder_factory.cc`): the GPU process's `MojoVideoDecoder` first, then libvpx, dav1d, and `FFmpegVideoDecoder`. On a Mac the GPU process runs `VideoToolboxVideoDecoder`. Chromium parses the stream and tracks reference frames itself (`H264Decoder` with `VideoToolboxH264Accelerator`), and VideoToolbox reconstructs the pictures.

`FFmpegVideoDecoder` only ever handles H.264. With the `Chromium` config, `avcodec_find_decoder` finds nothing, so it declines and the pipeline errors out. It does not crash.

`VideoToolboxVideoDecoder` is already in the official CEF build, and in our codec build. `strings` on both 156.0.31 frameworks finds it, with `mp4_stream_parser.cc`. Only the gate in front of it is closed.

### AAC through AudioToolbox

`AudioToolboxAudioDecoder` exists, but only for xHE-AAC (and AC3 and E-AC3 when those are on):

- `CanUseAudioToolbox` returns true only for `AudioCodecProfile::kXHE_AAC`.
- `CreateDecoder` sets `kAudioFormatMPEGD_USAC` and `CHECK`s the profile is xHE-AAC.
- `GpuMojoMediaClientMac` advertises only `{kAAC, kXHE_AAC}`.

Plain AAC-LC and HE-AAC go to `FFmpegAudioDecoder`. Without FFmpeg's `aac` decoder there is no AAC at all, and since H.264 sites pair it with AAC, the whole video fails, not just its sound.

The patch for Media Source (Twitch, X, Reddit, most sites):

1. `CanUseAudioToolbox`: accept every AAC profile.
2. `CreateDecoder`: use `kAudioFormatMPEG4AAC` for profiles other than xHE-AAC. The code already builds an `esds` magic cookie from the AudioSpecificConfig and asks `AudioFormatGetProperty(kAudioFormatProperty_FormatInfo)` to fill in the rest. That works for LC, HE-AAC and HE-AAC v2.
3. Set the loudness target only for xHE-AAC, as its comment already intends.
4. `GpuMojoMediaClientMac`: advertise AAC LC, HE-AAC and HE-AAC v2 too.

The patch for a plain `<video src="x.mp4">`, which FFmpeg's demuxer reads:

5. `media/ffmpeg/ffmpeg_common.cc`: FFmpeg fills in `sample_fmt` only when it has the decoder. Chromium already handles this for AC3 and E-AC3, which it demuxes with FFmpeg and decodes elsewhere: "For AC3/EAC3 we enable only demuxing, but not decoding, so FFmpeg does not fill |sample_fmt|". AAC needs the same few lines. This is likely the "sample format unknown" failure in CEF issue 3559.

Symphonia, Chromium's Rust audio decoder, is on by default but built without AAC (`features = [flac, mpa, vorbis, pcm, ...]`), so it is no way around this, and no new risk.

### Is the MP4 demuxer or the H.264 parser encumbered?

Code facts, not legal ones:

- The official CEF build that tandem ships today already contains FFmpeg's `mov` demuxer, Chromium's `mp4_stream_parser`, and the VideoToolbox H.264 decoder code. `proprietary_codecs` makes them reachable for H.264 and AAC. It does not add much new code: Chromium's H.264 and AAC config parsers, the TS and HLS parsers, and the gates.
- Chromium's H.264 code parses headers and tracks reference frames. It reconstructs no pixels. Apple's framework does that.

Whether parsing and reference tracking count as practising AVC patents, and whether ISO BMFF (MP4) patent pools reach a demuxer, are legal questions. See below.

## 2. When VideoToolbox says no

- **Apple Silicon requires hardware.** `video_toolbox_h264_accelerator.cc` sets `allow_software_decoding=false` on arm64 (true only on Intel). `GetSupportedVideoDecoderConfigs` advertises H.264 Baseline to High, 8-bit 4:2:0, 64 by 64 to 4096 by 4096.
- **Outside that range** (High 10, 4:2:2, 4:4:4, under 64 pixels, over 4096), Chrome falls back to FFmpeg. We would have nothing, and the video fails. These are rare on the web. Tiny previews under 64 pixels are the most likely to show up.
- **Apple's own software decoder is a fallback that still avoids FFmpeg.** VideoToolbox has a software H.264 decoder, used when `RequireHardwareAcceleratedVideoDecoder` is false. Chromium already does this for HEVC: "because we allow the OS software decoder we report the minimum possible HEVC encode size". An optional two-line patch would do the same for H.264: allow software decoding and lower the minimum size to 16. Which profiles Apple's software decoder takes is not checked yet.
- **No GPU process, or decode turned off.** `--disable-accelerated-video-decode`, a GPU blocklist entry, or a GPU process that keeps crashing turns off `MojoVideoDecoder`, and H.264 stops playing. On Apple Silicon blocklisting is unlikely. It is the honest failure mode, and the check in section 5 uses it on purpose.
- **Audio has no such gap.** AudioToolbox's AAC decoder is software, on every Mac. Profiles it may not decode, such as AAC Main and LTP, are rare on the web.
- **WebRTC and WebCodecs.** With `media_use_openh264=false`, WebRTC offers H.264 only where hardware decode exists, and encodes with VideoToolbox. `MayHaveAndAllowSelectOSSoftwareEncoder` already picks the OS encoder on a Mac when no bundled encoder is built. WebCodecs `isConfigSupported` with `hardwareAcceleration: "prefer-software"` will say no for H.264.

## 3. What other Chromium browsers do

| Browser | H.264 and AAC on macOS | Source |
| --- | --- | --- |
| Chrome | FFmpeg's decoders, plus VideoToolbox. Google holds the licenses | Chromium |
| Brave | `proprietary_codecs=true ffmpeg_branding="Chrome"`, so FFmpeg's decoders | [brave-core `infra/config/generated/defaults/blink_platform_defaults.gni`](https://github.com/brave/brave-core/blob/master/infra/config/generated/defaults/blink_platform_defaults.gni) |
| Electron | `ffmpeg_branding="Chrome"` in `libffmpeg.dylib`. Also builds a `Chromium` one for apps to swap in | [electron `build/args/all.gn`, `ffmpeg.gn`](https://github.com/electron/electron/tree/main/build/args) |
| ungoogled-chromium | `ffmpeg_branding="Chrome"` | [`flags.macos.gn`](https://github.com/ungoogled-software/ungoogled-chromium-macos/blob/master/flags.macos.gn) |
| Vivaldi | FFmpeg without proprietary codecs, and its own `platform_media` code that hands H.264 and AAC to macOS. Has broken before when Chromium blocklisted older GPUs | Vivaldi forum: [1](https://forum.vivaldi.net/post/368142), [2](https://forum.vivaldi.net/topic/34199/why-is-ffmpeg-dll-included-in-vivaldi-path-on-windows) |
| Opera | Wrote the `platform_media` code Vivaldi took. Its current setup was not checked | Not checked |
| Arc | Closed source. Not checked | |

Vivaldi is the only one found that ships H.264 without FFmpeg's decoders. It carries a large patch set of its own, from before Chromium had VideoToolbox in the GPU process. Most others ship FFmpeg's decoders and either hold licenses or leave the question alone. Who holds what is not public, and this doc does not guess.

## 4. What the change would look like

### GN args

Current `build-cef-codecs.sh`:

```
is_official_build=true proprietary_codecs=true ffmpeg_branding=Chrome
```

Proposed:

```
is_official_build=true proprietary_codecs=true ffmpeg_branding=Chromium
media_use_openh264=false
```

`media_use_openh264=false` matters as much as the branding. The codec build ships Cisco's OpenH264 encoder (its strings are in our 156.0.31 build and not in the official one), and WebRTC's FFmpeg H.264 decoder. Cisco's royalty cover is only for Cisco's own prebuilt binaries, not for OpenH264 compiled into an app, so it is the same patent question as FFmpeg's decoders.

### Chromium patches

This needs one. The memory note says custom Chromium patches are a later route, for speed. This is a different kind: small, for correctness, in files that change rarely. It is the human's call.

| File | Change | Size |
| --- | --- | --- |
| `media/BUILD.gn` | Drop the assert, as CEF issue 3559 did | 1 line |
| `media/filters/mac/audio_toolbox_audio_decoder.cc` | Accept AAC LC and HE-AAC, `kAudioFormatMPEG4AAC` | about 25 lines |
| `media/mojo/services/gpu_mojo_media_client_mac.cc` | Advertise those profiles | 3 lines |
| `media/ffmpeg/ffmpeg_common.cc` | Sample format for AAC demuxed by FFmpeg | about 5 lines |
| `media/gpu/mac/video_toolbox_*` | Optional. Apple's software fallback for H.264 | 2 lines |

The patch could also go upstream to Chromium, as a "platform AAC" option to match `enable_platform_hevc`, or to CEF on issue 3559. Then we stop carrying it.

The script would keep the patches in `scripts/release/cef-patches/` and apply them after CEF's own, in the `sync` phase, stopping if one does not apply. On a cef-rs bump, a patch that no longer applies stops the build early, before hours of compiling.

### Time to build

- The checkout is the same, so `sync` is quick on an existing work dir.
- The args touch the media build flags, FFmpeg and WebRTC, and the ThinLTO link redoes the whole framework. On an APFS work dir, expect well under the full 2.5 hours, but this is not measured. On the HFS+ disk every run is a full 2.5 hours (see `cef-codecs.md`).
- Build it in a second out dir, or a second work dir, so the current dev build stays usable while it runs.
- Writing and testing the patch: about a day, plus one or two builds.

### How a release gets the archive

The same open follow-ups as `cef-codecs.md`: build it on a CI Mac per cef-rs bump, publish the archive and its SHA-256, and have `release-macos.sh` download and check it in place of the official one. The repo is private for now, so a GitHub release asset here needs a token at download. That is fine for our own release machine.

Licensing paperwork gets easier. FFmpeg's config is the `Chromium` one again, so the `sources.sh` check that refuses H.264, HEVC and AAC decoders keeps passing unchanged. The source to offer becomes the CEF commit, the Chromium tag, the build script and its patches, all in this repo.

## 5. Cheap checks

Done for this doc, with no build:

- Diffed the `Chrome` and `Chromium` FFmpeg configs for `mac/arm64` at the pinned revision. Table above.
- `strings` on our 156.0.31 codec build against the official 156.0.31. The codec build adds OpenH264, WebRTC's `H264DecoderImpl` ("FFmpeg H.264 decoder not found."), and the bitstream converter. Both already have `VideoToolboxVideoDecoder`, `AudioToolboxAudioDecoder` and `mp4_stream_parser`.
- `strings` cannot prove FFmpeg's decoders are absent. The framework has no symbols, and Chromium's FFmpeg build leaves out its log messages: none of `h264dec.c`'s or `aacdec.c`'s messages appear even in the codec build.

Before a full build, with the external disk attached (minutes):

- `gn gen` a second out dir with the proposed args. Without the patch it must stop at the assert. With it, `gn desc <out> //third_party/ffmpeg:ffmpeg_internal sources` must list no `h264dec.c`, `h264_*.c` or `aacdec*.c`, and `gn args <out> --list=media_use_openh264 --short` must say false.

After a build:

- `just media-test --require codecs`. Every H.264 and AAC case must play, from files and through Media Source.
- The same with Chromium's `--disable-accelerated-video-decode`. H.264 must now fail. That proves no software H.264 decoder ships. This is the CEF maintainer's own suggested check.
- In a tab: `VideoDecoder.isConfigSupported({codec: "avc1.42E01E", hardwareAcceleration: "prefer-software"})` resolves unsupported.
- No `h264dec.o`, `aacdec*.o` or `openh264` objects under the out dir's `obj/third_party`.
- `chrome://media-internals`, if Alloy serves it, names `VideoToolboxVideoDecoder` and `AudioToolboxAudioDecoder` as the decoders.
- Turn these into a `--suite apple-decoders` in `media-test`, so a release can check its archive.

## Legal questions

These need a lawyer. This doc does not answer them.

1. **Apple's licenses.** Apple licenses AVC and AAC for macOS. Does an app that calls VideoToolbox and AudioToolbox to decode need its own license from Via LA, or is the decoding covered as use of the OS? This is the whole premise.
2. **Chromium's own H.264 code.** tandem would ship Chromium's H.264 header parser and reference frame tracking, with Apple doing reconstruction. Does that make tandem an "AVC decoder" product under the AVC pool license? Most of that code is already in the official CEF build tandem ships today, unreachable for H.264.
3. **Containers.** FFmpeg's MP4 demuxer is in the official build already. Chromium's MP4, MPEG-2 TS and HLS parsers would be added. Do pools for ISO BMFF or MPEG-2 Systems reach a demuxer in a free app?
4. **Encoders.** WebCodecs, WebRTC and MediaRecorder would encode H.264 and AAC through VideoToolbox and AudioToolbox. Same question as 1, for encoding.
5. **Distribution.** tandem is free and open source to be. Is anything different for a free download, and for a fork that builds the same source?

## Recommendation

Do it, in this order:

1. **Ask the lawyer question first, or in parallel.** If the answer to 1 is no, none of this helps, and the choice is a Via LA license or no H.264. It is the cheapest step and it gates the rest.
2. **Run the `gn gen` check** (minutes, needs the external disk). It confirms the args and the assert with no build.
3. **Write the patch and build once** (about a day, plus a build of up to 2.5 hours, run with the human's OK). Then run the checks in section 5.
4. **Offer the patch upstream**, to CEF issue 3559 or to Chromium, so we stop carrying it.
5. **Host the archive and switch releases**, the existing follow-ups in `cef-codecs.md`.

Known costs: H.264 that Apple's hardware rejects does not play, unless the optional software fallback patch goes in. A Mac where the GPU process is off plays no H.264. We carry about 40 lines of Chromium patch per CEF bump until it lands upstream.

If this goes ahead, it becomes an ADR that supersedes the licensing part of ADR 0030.
