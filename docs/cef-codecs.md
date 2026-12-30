# CEF with H.264 and AAC

The official CEF download has no proprietary codecs. Without them, Twitch, X, Reddit, TikTok, Vimeo, Kick and any plain H.264 `.mp4` fail in visible tabs. `scripts/release/build-cef-codecs.sh` builds the same CEF release from source with H.264 and AAC turned on, decoded by macOS. tandem ships no H.264 or AAC decoder of its own: VideoToolbox decodes H.264 and AudioToolbox decodes AAC, as in Safari and Firefox.

Dev builds and releases both use our build. The justfile sets `CEF_PATH` to `~/.local/share/cef-codecs`, where the script installs it, and `release-macos.sh` builds from the same place.

## Build it

```sh
just build-cef-codecs                       # work dir /Volumes/cef-build, see below
just build-cef-codecs --from gen            # after changing a patch: minutes, not hours
just build-cef-codecs --work /path --jobs 6 # or CEF_BUILD_DIR and CEF_BUILD_JOBS
```

The work dir is `/Volumes/cef-build`, an APFS image the script attaches when it is not mounted. Without the image it falls back to `/Volumes/External-ssd/cef-build`, where every run is a full build. See Build speed. Both are on the maintainer's Mac. On any other Mac, pass `--work DIR` with a folder on a disk with 150 GB free.

### Running a build

`just build-cef-codecs` starts the build as a launchd job and waits for it, through `scripts/release/cef-build-job.sh`. It prints the phases and exits with the build's status. If the wait stops, because a turn ended or a command timed out, the build goes on. `just build-cef-codecs --attach` waits for it again.

- The job builds from a copy of the script and the patches, so you can edit or switch branches meanwhile. The copy and the log are in `~/Library/Logs/tandem/cef-build/<time>/`.
- One build runs at a time. A second waits for the lock, so don't wrap it in one of your own.
- Never start a build with `launchctl submit`. It restarts the job each time it ends: on 2026-12-20 a 3 minute build looped for 93 minutes while a release waited on it. launchd also holds such a job back. In three alternating runs, with other work on the Mac, it read files at 383 to 1,680 a second and hashed at 186 to 731 MB/s. The same work with `ProcessType` `Interactive`, which the job uses, did 2,650 to 4,070 and 2,239 to 2,450.

The script runs five phases: `sync`, `gen`, `build`, `distrib` and `install`. Each is safe to run again. `--from build` resumes at a phase, and `--only distrib` runs one. Each phase also logs to `logs/` in the work dir.

The first build of a CEF version makes a distribution archive. It prints the archive's SHA-256 and installs it at `~/.local/share/cef-codecs/<cef version>/cef_macos_aarch64`, the layout `cef-dll-sys` reads. `CEF_CODECS_INSTALL` installs it elsewhere. The install is 340 MB, so tandem builds work with the work disk unplugged.

## Build tandem against it

```sh
just bundle-shell
```

Every shell recipe uses it through `CEF_PATH`. The bundle script stops if `CEF_PATH` holds no build of ours, which it marks with `tandem-codecs.txt`, so a build never falls back to the codec-free download by mistake. On a Mac without our build, run `just build-cef-codecs` first, or set `CEF_PATH=$HOME/.local/share/cef` to use the official download without H.264 and AAC.

`just release` uses the same build, and refuses to run without it. Switching `CEF_PATH` between our build and the official download rebuilds `cef-dll-sys` and the crates that link it, which takes a few minutes.

Check it worked:

```sh
/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' \
  "target/bundle/tandem-shell.app/Contents/Frameworks/Chromium Embedded Framework.framework/Resources/Info.plist"
```

In a tab, `MediaSource.isTypeSupported('video/mp4; codecs="avc1.42E01E"')` and `MediaSource.isTypeSupported('audio/mp4; codecs="mp4a.40.2"')` must both be true. With the official build they are false.

## What it builds

- CEF 160.1.0, branch 8195, commit `2ac1e63`, on Chromium 160.0.8195.45. CEF itself names 160.0.8195.19, which lacks some of the critical security fixes 158 carried as patches. So `chromium_version` in the script takes Chrome's stable release instead, and `cef-patches/cef-own/160.0.8195.45.patch` moves the three of CEF's own patches that no longer fit. The sync stops if one still does not apply. CEF calls this branch a beta until January 5 2027, when Chrome 160 reaches everyone. When CEF names a Chromium at least as new, set `chromium_version` to empty and delete `cef-own/`.
- arm64, Release only, minimal distribution.
- `is_official_build=true proprietary_codecs=true ffmpeg_branding=Chromium media_use_openh264=false`, with ThinLTO and PGO as Chrome ships. `proprietary_codecs` turns on Chromium's MP4, ADTS and MPEG-2 TS parsers and the macOS decoder paths. The `Chromium` FFmpeg config has no H.264 or AAC decoder. `media_use_openh264=false` leaves out OpenH264 and WebRTC's FFmpeg H.264 decoder.
- Our patches from `scripts/release/cef-patches/`, applied after CEF's own. See below.
- `symbol_level=0` and no dSYMs, to save hours and disk. The unstripped framework still has every function name, and the install phase keeps it. See Symbolicating crashes.
- `treat_warnings_as_errors=false`, since our Xcode can be newer than the one Chromium tests with.

## Bindings

cef-rs has no 160 release yet. tandem keeps `cef = "=158.1.0"`, for three reasons:

- CEF versions its API. The bindings ask for version 15800 through `cef_api_hash`, and CEF 160 still supports every version from 13300 up. The framework then answers with the 15800 layouts.
- Between branches 8127 and 8195 only enums changed in `include/`. No struct, function or handler did.
- `cef-dll-sys` compiles CEF's wrapper from the installed headers, so the loader matches the framework.

`cef-dll-sys` looks for its CEF under the version it was released with, and refuses a newer one. So the script installs CEF 160.1.0 in a folder named `158.0.7`, with that version in `archive.json`. `include/cef_version.h` and `tandem-codecs.txt` name the real one, and the license scripts read that. `cef_rs_version` in the script holds the borrowed name. While it differs from `cef_version`, the script needs `CEF_CODECS_INSTALL`, since the default folder would replace the 158 build that every other checkout links.

When cef-rs ships 160, bump `cef` in `Cargo.toml`, set `cef_rs_version` to `cef_version`, and delete this section.

## Symbolicating crashes

The shipped framework is stripped, so a crash report names its frames after the nearest export, such as `ChromeWebAppShortcutCopierMain`. Those names are wrong. The install phase copies the unstripped framework to `$W/symbols/<uuid>/`, by the UUID the shipped one carries. A crash report gives that UUID in `image_uuids` and each frame's offset in `image_offset`:

```sh
atos -arch arm64 -l 0 -o "/Volumes/cef-build/symbols/<UUID>/Chromium Embedded Framework" 0x4fd4304
```

CEF 158.0.7 as shipped in 0.2.5 (`4C4C446A`) has no kept copy. Its frames were named by finding the same code in a later unstripped build of 158.0.7, with branch and address immediates masked.

## The patches

Chromium decodes H.264 through VideoToolbox already, with FFmpeg as its fallback. It decodes AAC through FFmpeg, except xHE-AAC. Four small patches make macOS the only decoder. A fifth, not about codecs, lets tandem prerender links. A sixth shows macOS's screen sharing picker. A seventh lets tandem capture a page's frame without a DevTools session. A ninth lets an unloaded tab keep its history. Each file starts with a note on what it changes and why.

| Patch | What it does |
| --- | --- |
| `0001` | Drops the `media/BUILD.gn` assert that refuses `proprietary_codecs` with the `Chromium` FFmpeg config |
| `0002` | Decodes every AAC profile through AudioToolbox, in the GPU process. HE-AAC and HE-AAC v2 at full rate. Strips ADTS headers first |
| `0003` | Lets FFmpeg demux AAC in MP4 that it cannot decode, for a plain `<video src>` |
| `0004` | Lets VideoToolbox use Apple's software H.264 decoder for what the hardware rejects, such as video under 64 pixels |
| `0005` | Lets the human's tabs prerender links, behind `--enable-cef-prerender`, which tandem always passes. Keeps a prerendered page out of the tab's main frame and its handlers until it is shown. |
| `0006` | Shows macOS's screen sharing picker for `getDisplayMedia`, behind `UseSCContentSharingPicker`, rather than capturing the whole main display. `SCContentSharingPickerAnySource` lets it offer windows too. tandem turns both on. |
| `0007` | Answers `Tandem.captureSurface` in CEF's DevTools controller with a copy of the page's surface, so last and seen frames open no DevTools session in the page's renderer. See `docs/research/instant-experiments.md` |
| `0009` | Answers `Tandem.discard` in CEF's DevTools controller: discards a hidden page as Chrome's tab discarding does, keeping its browser and back and forward history. Needs the `WebContentsDiscard` feature, which tandem turns on only with `TANDEM_DISCARD_KEEPS_HISTORY`. See `docs/research/instant-everything/discard-keeps-history.md` |
| `0012` | Hands the password manager's save offer to tandem, answers `Tandem.setPasswords`, `Tandem.answerPasswordSave` and `Tandem.addLogins`, and keeps the password manager off in tabs tandem did not turn on. Turning a tab off takes back the logins and filled values its pages hold. Turns off the leak check and auto sign-in. |
| `0013` | Keeps Chromium's Safe Storage secret, the key for cookies and saved passwords, in the data protection keychain, where only tandem's keychain access group reads it. Built on CEF 158.0.7, not yet run in a signed build. |
| `0014` | Answers the passwords page: `Tandem.listPasswords`, `Tandem.revealPasswords`, `Tandem.removePasswords`, `Tandem.restorePasswords` and `Tandem.unblockPasswords`, only on a hidden page of tandem's own. Keeps a tab an agent holds from reading a clipboard marked as a password. |
| `0016` | Hands FedCM's dialogs to tandem as `Tandem.fedcm*` events and takes `Tandem.setFedCm`, `Tandem.answerFedCm` and `Tandem.fedcmPopupShown`, so tandem draws the account chooser and opens the identity provider's popup. Stops the crash an Alloy tab hit when a page asked for FedCM. In a tab tandem did not turn on, such as an agent's, every FedCM request fails at once and auto re-authentication is off. |
| `0017` | Adds `--tandem-saved-frames`, `--tandem-frame-cull-secs` and `--tandem-discardable-limit-mb`, for measuring memory: how many tabs keep their last frame on the GPU, how soon a hidden tab's frame goes, and the cap on discardable memory. Without them nothing changes. See Memory findings in `docs/performance.md` |
| `0018` | Adds `--tandem-release-video-after-enumeration`: an `enumerateDevices()` starts the timer of `ReleaseVideoSourceProviderIfNotInUse`, so the video capture process exits after a page that only enumerated. Without it nothing changes. `TANDEM_RELEASE_VIDEO_AFTER_ENUMERATION` passes it. See "Utilities and fixed per-process cost" in `docs/performance.md` |
| `0019` | Adds `--tandem-shared-worker-process`, which starts each shared worker in a renderer of its own instead of its creator's, so a closed tab's renderer ends rather than staying alive with the worker and the closed page's memory. tandem passes it unless `TANDEM_SHARED_WORKER_PROCESS=0`. See the extra renderer in `docs/research/memory-floor.md` |
| `0020` | Stops the first Bluetooth prompt freezing the app. Chromium also called `IOBluetoothDevice pairedDevices` on a pool thread to show the prompt, and when the human answered, IOBluetooth deadlocked that thread and the main thread. The CBCentralManager it makes first shows the prompt on its own. Seen signing in to Google with a phone passkey on a fresh profile |
| `0023` | Lets a page's compositor go without the browser's main thread waiting on the GPU process, at each tab hide and close. Off with `--disable-features=AsyncRootFrameSinkTeardown`. From Ardia. See `docs/research/ardia-patches.md` |
| `0024` | Restarts the GPU process when its compositor thread has hung for 25 s. Off with `--disable-features=VizCompositorHangWatchdog`. From Ardia. Check it with `just gpu-hang-check` |
| `0025` | Zeroes decrypted passwords in the browser process before their memory is freed. From Ardia, with a test of ours. See Testing 0025 |
| `0030` | Lets Chromium keep passkeys on this Mac with Touch ID, in the keychain access group the app is signed with that ends in `.webauthn`. Asks tandem before each passkey request: `Tandem.setPasskeys` turns them on in a tab, `Tandem.passkeyAsked` asks, `Tandem.answerPasskey` answers. Off or unanswered, the page gets `NotAllowedError` at once. The dialog says "This device", not "Your Chrome profile". See the passkey flow in `docs/architecture/pages.md`. Applies to Chromium 158 and 160 |
| `0031` | Centers Chromium's passkey and security key dialog over the page. tandem's pages sit in no `views::Widget`, so Chromium sized the dialog and left it in a corner of the screen |

The sync and gen phases apply them, and skip one already applied. A later patch can edit lines an earlier one added, as `0009` does on `0007`, so the script finds the applied ones on copies of the files, taking them off from the last down. The tree and its file times stay as they are. A patch that applies neither way stops the build there, before hours of compiling. They also take off patches an earlier build left in the tree that are not in this build's folder, so the framework never holds an unlisted patch. If one does not reverse, the build stops and names it.

What still does not play, as in Safari: H.264 High 10, 4:2:2 and 4:4:4. H.264 needs the GPU process, so with `--disable-accelerated-video-decode` it does not play. A raw `.aac` file in a plain `<audio>` element does not play, since FFmpeg's ADTS demuxer is not in the `Chromium` config. AAC through Media Source does.

## Time and disk

Measured on an M4 Pro with 12 cores and 24 GB, 8 jobs, on a Thunderbolt SSD:

| Phase | Time |
| --- | --- |
| sync | 15 min |
| gen | under 1 min |
| build | 99 min on APFS, under 2 min after a patch change. See Build speed |
| distrib and install | 1 min |

A first build takes about 3 hours. The build was 149 and 152 minutes in two full runs. With the macOS decoder args, which leave FFmpeg's decoders and OpenH264 out, two full builds in December 2026 took 101 and 110 minutes, and moving the checkout to a new CEF branch from the git cache took 7 minutes.

Disk: 73 GB in the work dir. That is 44 GB of Chromium source with no history, 12 GB of build output and 27 GB of caches, mostly the git cache that speeds up later syncs. The installed distribution is 340 MB, the same as the official one. The script keeps depot_tools, vpython, CIPD, git and siso caches and logs in the work dir, off the home disk. Give a first build 150 GB free.

## Build speed

Measured on 2026-12-06, on an M4 Pro with 12 cores and 24 GB, 8 jobs, with the release args (ThinLTO and PGO).

| What | HFS+ work dir | APFS image |
| --- | --- | --- |
| Full build | 100 to 110 min, one stalled after 2.5 h | 99 min |
| Change one patch, then `--from gen` | the full build again | 101 s build, 57 s distrib, 7 s install |
| Debug `just bundle-shell` after a new install | 7 s | 7 s |

A one-patch rebuild compiles the few files the patch touches, 14 s here, then relinks the framework. The link is most of it: 81 s with ThinLTO's cache warm, 150 s cold. The cache is on by default in `out/Release_GN_arm64/thinlto-cache` and holds about 1.2 GB. With distrib and install, a patch change goes from 100 minutes to under 3, about 35 times faster.

Skipping `gn gen` and the archive when they are not needed took a one-file rebuild from 204 s to 116 s, the average of two runs each on 2026-12-22, with warm caches and the runs interleaved.

| Phase | Before | Now |
| --- | --- | --- |
| gen | 13 s | 1 s |
| build | 128 s | 111 s |
| distrib | 55 s | skipped |
| install | 7 s | 3 s |

A patch that touches more files takes longer: 78 steps took 3.5 minutes and 625 steps took 9.

On the Rust side, cargo watches the files under `CEF_PATH`, so a new install recompiles `cef-dll-sys`, `cef`, `tandem-engine-cef` and `tandem-shell`, 6 s in a debug build. Pointing `CEF_PATH` at a new folder for the first time took 49 s. Neither is worth working around.

### Why APFS

Siso compares each output's time on disk with the sub-second time it logged. HFS+ keeps whole seconds, so every output looks stale and each run rebuilds everything. HFS+ also slows full builds down. On the HFS+ disk a build spent 95% of its CPU time in the kernel and 5% compiling, with memory free, and one stalled for good. In the APFS image the same build spends about 80% of its time compiling.

The image is a sparse bundle on the same SSD. It grows as needed and leaves the disk's format alone. Make it once:

```sh
hdiutil create -type SPARSEBUNDLE -fs APFS -size 500g -volname cef-build \
  /Volumes/External-ssd/cef-build.sparsebundle
```

When it is not mounted, the script attaches it and uses `/Volumes/cef-build` as the work dir. Copying the git and CIPD caches over from an old work dir and syncing from them took 35 minutes, not a fresh download.

The script attaches it through launchd. An image attached from an agent's shell goes away when that agent's session ends: on 2026-12-22 a test image attached from a shell vanished within 5 minutes, while this one, attached by launchd at the same time, stayed. That likely explains the times the image dropped off during builds. Don't attach it by hand from an agent. If a build seems stuck, check that `/Volumes/cef-build` is still mounted: siso keeps spinning when it is not.

Don't put an ASIF image on an HFS+ disk. It read small files about 1.5 times faster than a fresh sparse bundle, but on 2026-12-21, minutes after we moved to one, the Mac kernel panicked in the HFS+ driver while `diskimagesiod` was serving it. One panic, so not proof, but not worth a second try.

### Iterating on a patch

1. Edit `chromium/src` in the image, or the patch file.
2. Run `just build-cef-codecs --from gen`. Gen applies the patches not yet applied, and skips `gn gen` when the CEF commit and `GN_DEFINES` are the same. Siso reruns gn itself when a `BUILD.gn` changes. The build makes only the framework, and install copies it next to the headers already in `~/.local/share/cef-codecs`, with no archive. It is the same framework the archive would hold, checked file by file.
3. Rebuild tandem with `just bundle-shell`.

Don't run the sync phase while iterating. On the pinned commit it would reset every file CEF and we patch, and the next build would recompile all that includes them. The script now skips gclient sync when CEF is already at the pinned commit. `CEF_CODECS_FORCE_SYNC=1` runs it anyway.

To try a patch without touching everyone's CEF, set `CEF_CODECS_INSTALL` to another folder and build tandem with `CEF_PATH` pointing there.

### Testing 0025

`tandem_wipe_unittests` looks at every block of memory as it is freed, for a password it just handled. No normal build makes it. Once the tree has built CEF, hold the build lock, keep a copy of `out/Release_GN_arm64/args.gn` in `chromium/src`, and add this line to it:

```
root_extra_deps=["//components/password_manager/core/browser/tandem"]
```

Then run `gn gen out/Release_GN_arm64`, build `tandem_wipe_unittests` with `autoninja` and run it with `--single-process-tests`. It took 7 steps and about 20 seconds. Put `args.gn` back afterwards and run `gn gen` again.

On 22 December 2026 all 3 tests passed with the patch. With the patch's two `.cc` changes taken off, the password was still readable in 2 blocks freed by `PasswordString` and in 5 freed while decrypting.

### The development build

`--dev` builds a second configuration in `out/Dev_GN_arm64`. It is not official, so no ThinLTO, no PGO and no DCHECKs, and it builds only the framework. It installs to `~/.local/share/cef-codecs-dev`, with the release install's headers. Release builds refuse it, since its speed and memory are not what we ship.

It is not measured, and with a release rebuild under 2 minutes it is not the default way to iterate. It would cost a second full build, roughly an hour, and its numbers would not reflect the release. Keep it for a long run of patch changes where the link time matters. CEF supports a component build only for debug builds, and it can't make a distribution, so tandem can't use one.

### Parallelism

At 8 jobs the full build kept about 8.3 steps running on average, the CPU was 16% idle, and the Mac barely swapped, 165 MB over the whole build. 10 jobs might take about 15% off a full build. That is not measured, and 8 leaves the Mac usable, so the default stays at 8. A rebuild after a patch change is link bound, so jobs make no difference there.

The full build ran 13.7 hours of steps in 99 minutes. C++ compiles were 12.4 hours of that. The framework link was 2.5 minutes.

### Patched files first

The first build in a new out dir compiles the files our patches touch before the rest, 30 of them today, and stops if one fails. Those files need about 7 minutes of steps from cold, estimated from the full build's log, so a patch that no longer compiles should show up in about 10 minutes, not near the end. `logs/patched.log` names every one that failed. Nothing is built twice. Files under `cef/` are not checked early, since they need Chromium's packed resources, which come late.

### Where a full build's time goes

Measured on 2026-12-22 from the full build of 2026-12-06, and by running its own compile commands into a scratch folder at 8 jobs.

- 96% of the time in steps is CPU time, so the disk and siso have little left to give. Siso's source at main has no file flush for outputs.
- About 90% of a C++ compile is clang reading headers, not generating code. The release args turn precompiled headers off.
- Precompiled headers with `-fpch-instantiate-templates` cut that sharply. All 1,062 files of `content/browser` took 1.3 minutes against 6.1 in the full build, and `blink/renderer/core` 6.5 against 13.0 with other work on the Mac. Of 36,426 functions compared in 300 files, 15 had different machine code. Blink's object files grow to about twice the size, and what that costs the link is not measured.
- A new PGO profile comes with most Chromium updates, and its file name is on every compile command, so an update recompiles everything even when the source barely changed.

### Remote execution

Not worth it for us now. Researched, not tried, and nothing was signed up for.

- Siso talks to any REAPI server: `-reapi_address`, `-reapi_instance` and `-reapi_insecure`, with a `build/config/siso/backend_config/backend.star` that names the worker platform. BuildBuddy, EngFlow and a self-hosted Buildbarn all speak REAPI.
- Mac targets can compile on Linux workers. Chromium's siso config uploads the macOS SDK headers as inputs and runs a Linux clang. Electron and Vivaldi build Mac Chromium on Linux workers this way. Linking on a Mac stays local: siso's Mac config refuses remote links.
- What it would give: a full build's compile spread over 64 to 80 remote cores, perhaps 15 to 25 minutes, plus the local link and moving about 10 GB of objects home. So 99 minutes might become 30 to 40. A patch rebuild stays the same, since the link is local and already most of it.
- Cost: BuildBuddy's free tier has 80 cores and 100 GB of cache transfer a month, about one full build. A self-hosted Buildbarn on a cloud VM costs about $2 to $4 of compute per full build, plus $30 to $60 a month to keep its storage up. Estimates, not quotes.
- A remote cache would not make a CEF bump cheap. A new Chromium tag changes most compile inputs, so most steps miss. It would help only if another machine had built the same version first.

Full builds happen once per CEF bump, run unattended, and now take 99 minutes. The patch loop, which is what we wait on, is under 3 minutes locally. Revisit remote execution if we build CEF on CI for each bump.

## Needs

- An arm64 Mac.
- Xcode. CEF branch 8195 asks for Xcode 27.0 with the 27.0 SDK on macOS 26.6 or newer. Xcode 27.2 works. Chromium's pinned 26.5 SDK applies only to Google's internal Xcode, so the system Xcode is used.
- Python 3, git and curl. The script fetches depot_tools itself.

## Rebuild for a new CEF release

When cef-rs moves to a new CEF version:

1. Find the CEF version, branch and full commit hash in the new `cef-dll-sys` version (`156.7.0+156.0.31` means CEF 156.0.31). The commit is in the official archive name, as `+g<hash>`.
2. Update `cef_version`, `cef_branch` and `cef_commit` at the top of `scripts/release/build-cef-codecs.sh`, or pass `CEF_CODECS_VERSION`, `CEF_CODECS_BRANCH` and `CEF_CODECS_COMMIT`.
3. Check the branch's Xcode needs on CEF's branches page.
4. Run the script again with the same work dir.
5. If a patch no longer applies, the sync phase stops. Make the same change by hand in `chromium/src`, write the patch again with `git -C chromium/src diff -- <files>` under its note, and run `--from gen`.

A CEF release that keeps the Chromium tag reuses the checkout and the build output, so only what changed compiles. Most CEF releases move to a new Chromium tag, even on the same branch, as 158.0.7 did. The script passes `--force-update`, so CEF's `automate-git.py` deletes the old checkout, build output included, and checks the new tag out from the git cache. That and the build are a full first build.

If that sync dies partway, `automate-git.py` sees the new tag already checked out and does not sync again, so the dependencies stay half fetched. Finish it by hand in `chromium_git/chromium`, with the script's environment: `gclient sync --nohooks --no-history`, then `gclient runhooks`, then run the script with `--from gen`. Or delete `chromium_git/chromium/src` and run the script again.

## Licensing

H.264 and AAC are covered by patents. The official CEF build leaves them out for that reason. Our build ships no H.264 or AAC decoder either. It hands both to macOS, which is licensed for them, as Firefox and Safari do on a Mac. and [Licenses](licenses.md), under H.264 and AAC.

`release-macos.sh` refuses a CEF without this build's marker, `tandem-codecs.txt`, naming `ffmpeg_branding=Chromium` and `media_use_openh264=false`. `sources.sh` refuses it too, and still refuses an FFmpeg config that decodes H.264, HEVC or AAC.

## Follow-ups

- Offer the patches upstream, to CEF issue 3559 or to Chromium, so we stop carrying them.
- Run the build on a CI Mac for each cef-rs bump, and publish the archive with its SHA-256 for release builds to download.
- Host the archive, so other Macs and CI download it instead of building it.

DRM is separate. Widevine is off for now (see Widevine in `docs/licenses.md`). With `TANDEM_WIDEVINE=1` it works with either build, and some licenses need Verified Media Path signing. See `docs/media.md`.
