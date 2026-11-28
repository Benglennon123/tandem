# 0026. CEF stays, with our own codec build

- Status: proposed
- Date: 2026-11-28

## Context

ADR 0002 takes the official CEF minimal distribution, which cef-rs downloads. Spotify's CDN builds it without proprietary codecs, so there is no H.264 and no AAC.

Measured in a background run of the real app on CEF 156.0.31:

- Twitch, X, Reddit, TikTok, Vimeo, Kick and any plain H.264 `.mp4` fail to play.
- YouTube plays, because it serves VP9, AV1 and Opus.
- Widevine works already. Chromium's component updater fetches the CDM into the CEF cache about a minute after first launch. The gap is codecs, not DRM.
- A codec build of the same branch, swapped in through `CEF_PATH`, played every one of those sites. That build came from a third party and is not one we can ship. Its headers matched 156.0.31, so a codec build drops in with no code change.

The options were to leave CEF for another engine, to use someone else's codec build, or to build CEF ourselves.

## Decision

Keep CEF and cef-rs. Build CEF from source with proprietary codecs, at the exact CEF commit cef-rs pins.

- **Script.** `scripts/build-cef-codecs.sh` (`just build-cef-codecs`) runs CEF's own `automate-git.py` to sync and patch, then gn, autoninja and `make_distrib.py`. It builds arm64 Release with `is_official_build=true proprietary_codecs=true ffmpeg_branding=Chrome` and no symbols.
- **Same release as cef-rs.** The script pins the CEF version, branch and commit that `cef-dll-sys` pins. Bumping cef-rs means bumping those three values and running the script again.
- **Drop-in layout.** The script installs the distribution as `<dir>/<cef version>/cef_macos_aarch64` with an `archive.json`, the layout `cef-dll-sys` reads. No Rust code changes.
- **Opt in for now.** `CEF_CODECS_PATH` makes the bundle recipes (`bundle-shell`, `dmg`, `release`) use our build. `CEF_PATH` still defaults to the official download until our build has been proven in daily use.
- **No third-party binaries.** We build from CEF and Chromium sources only. Built binaries are never committed.

## Consequences

Easier:

- H.264 and AAC sites play in visible tabs, with the same CEF API, so the shell and engine code do not change.
- The build is one unattended script, so it can move to a CI Mac.

Harder:

- A build takes hours and about 150 GB of disk, and needs a recent Xcode. See `docs/cef-codecs.md`.
- Every cef-rs bump now needs a codec build before release, or the release falls back to no codecs.
- Shipping FFmpeg's H.264 and AAC decoders raises patent licensing questions that the official build avoids. That needs an answer before a public release ships our build. Decoding through Apple's VideoToolbox and AudioToolbox instead is a possible follow-up.
- We own the build's correctness. A wrong GN arg or a missed CEF patch is now our bug, not the CDN's.
