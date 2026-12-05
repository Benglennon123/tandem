# CEF with H.264 and AAC

The official CEF download has no proprietary codecs. Without them, Twitch, X, Reddit, TikTok, Vimeo, Kick and any plain H.264 `.mp4` fail in visible tabs. `scripts/release/build-cef-codecs.sh` builds the same CEF release from source with H.264 and AAC turned on. See ADR 0030 for why.

Dev builds use our build. The justfile sets `CEF_PATH` to `~/.local/share/cef-codecs`, where the script installs it. Releases still ship the official build, until shipping H.264 and AAC is cleared for licensing (see below).

## Build it

```sh
just build-cef-codecs                       # work dir /Volumes/External-ssd/cef-build
just build-cef-codecs --work /path --jobs 6 # or CEF_BUILD_DIR and CEF_BUILD_JOBS
```

Run it in the background, since it takes hours:

```sh
W=/Volumes/External-ssd/cef-build
mkdir -p "$W/logs" "$W/tools"
cp scripts/release/build-cef-codecs.sh "$W/tools/"
nohup "$W/tools/build-cef-codecs.sh" --work "$W" > "$W/logs/run.log" 2>&1 < /dev/null &
```

Run a copy, not the file in the checkout. Bash reads a script as it runs, so editing or switching branches mid-build can break it.

The script runs five phases: `sync`, `gen`, `build`, `distrib` and `install`. Each is safe to run again. `--from build` resumes at a phase, and `--only distrib` runs one. Logs go to `$W/logs`, one per phase.

It then prints the archive's SHA-256 and installs the distribution at `~/.local/share/cef-codecs/<cef version>/cef_macos_aarch64`, the layout `cef-dll-sys` reads. `CEF_CODECS_INSTALL` installs it elsewhere. The install is 340 MB, so tandem builds work with the work disk unplugged.

## Build tandem against it

```sh
just bundle-shell
```

Every shell recipe uses it through `CEF_PATH`. The bundle script stops if `CEF_PATH` holds no build of ours, which it marks with `tandem-codecs.txt`, so a build never falls back to the codec-free download by mistake. On a Mac without our build, run `just build-cef-codecs` first, or set `CEF_PATH=$HOME/.local/share/cef` to use the official download without H.264 and AAC.

`just release` sets `CEF_PATH` to the official download itself, in `scripts/release/release-macos.sh`. Switching between the two rebuilds `cef-dll-sys` and the crates that link it, which takes a few minutes.

Check it worked:

```sh
/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' \
  "target/bundle/tandem-shell.app/Contents/Frameworks/Chromium Embedded Framework.framework/Resources/Info.plist"
```

In a tab, `MediaSource.isTypeSupported('video/mp4; codecs="avc1.42E01E"')` and `MediaSource.isTypeSupported('audio/mp4; codecs="mp4a.40.2"')` must both be true. With the official build they are false.

## What it builds

- CEF 158.0.6, branch 8127, commit `23f1736`, the release cef-rs `=158.0.0` pins.
- arm64, Release only, minimal distribution.
- `is_official_build=true proprietary_codecs=true ffmpeg_branding=Chrome`, with ThinLTO and PGO as Chrome ships.
- `symbol_level=0` and no dSYMs, to save hours and disk.
- `treat_warnings_as_errors=false`, since our Xcode can be newer than the one Chromium tests with.

## Time and disk

Measured on an M4 Pro with 12 cores and 24 GB, 8 jobs, on a Thunderbolt SSD:

| Phase | Time |
| --- | --- |
| sync | 15 min |
| gen | under 1 min |
| build | 2.5 h |
| distrib and install | 1 min |

A first build takes about 3 hours. The build was 149 and 152 minutes in two full runs.

Disk: 73 GB in the work dir. That is 44 GB of Chromium source with no history, 12 GB of build output and 27 GB of caches, mostly the git cache that speeds up later syncs. The installed distribution is 340 MB, the same as the official one. The script keeps depot_tools, vpython, CIPD, git and siso caches and logs in the work dir, off the home disk. Give a first build 150 GB free.

## Use an APFS work dir for rebuilds

Chromium builds with siso. Siso compares each output's time on disk with the sub-second time it logged. HFS+ keeps whole seconds only, so on an HFS+ disk every output looks stale and each run rebuilds everything, about 2.5 hours. The script warns when the work dir is not APFS.

A first build or a new CEF branch is a full build anyway, so HFS+ costs nothing there. For quick re-runs and patch releases, keep the work dir in an APFS sparse bundle on the same disk. It grows as needed and leaves the disk's format alone:

```sh
hdiutil create -type SPARSEBUNDLE -fs APFS -size 500g -volname cef-build \
  /Volumes/External-ssd/cef-build.sparsebundle
hdiutil attach -nobrowse /Volumes/External-ssd/cef-build.sparsebundle
just build-cef-codecs --work /Volumes/cef-build
```

## Needs

- An arm64 Mac.
- Xcode. CEF branch 8127 asks for Xcode 27.0 with the 27.0 SDK on macOS 26.6 or newer. Xcode 27.2 works. Chromium's pinned 26.5 SDK applies only to Google's internal Xcode, so the system Xcode is used.
- Python 3, git and curl. The script fetches depot_tools itself.

## Rebuild for a new CEF release

When cef-rs moves to a new CEF version:

1. Find the CEF version, branch and full commit hash in the new `cef-dll-sys` version (`156.7.0+156.0.31` means CEF 156.0.31). The commit is in the official archive name, as `+g<hash>`.
2. Update `cef_version`, `cef_branch` and `cef_commit` at the top of `scripts/release/build-cef-codecs.sh`, or pass `CEF_CODECS_VERSION`, `CEF_CODECS_BRANCH` and `CEF_CODECS_COMMIT`.
3. Check the branch's Xcode needs on CEF's branches page.
4. Run the script again with the same work dir.

A patch release on the same branch reuses the checkout and the build output, so only what changed compiles. A new branch moves Chromium too, which is close to a full build.

## Licensing

H.264 and AAC are covered by patents. The official CEF build leaves them out for that reason. Shipping our build to users means shipping FFmpeg's H.264 and AAC decoders, which needs patent licenses through pools such as Via LA. Get advice before a public release uses this build. Development use is not affected. [Licenses](licenses.md) says what else changes, under H.264 and AAC.

## Follow-ups

- Decode AAC, and maybe H.264, through Apple's AudioToolbox and VideoToolbox instead of FFmpeg. macOS holds the licenses for those, so tandem would not ship patented decoders. [Apple decoders](research/apple-decoders.md) has the findings: doable with a small Chromium patch, pending a legal answer.
- Run the build on a CI Mac for each cef-rs bump, and publish the archive with its SHA-256 for release builds to download.
- Host the archive, so other Macs and CI download it instead of building it.
- Ship it in releases once the licensing question is answered, and drop the official path from `scripts/release/release-macos.sh`.

DRM is separate. Widevine is off for now (see Widevine in `docs/licenses.md`). With `TANDEM_WIDEVINE=1` it works with either build, and some licenses need Verified Media Path signing. See `docs/media.md`.
