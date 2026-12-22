# Licenses

What third-party software the app ships, where its licenses come from, and how they reach users. tandem's own code is under the Apache License 2.0, in `LICENSE` and `NOTICE`.

## What the bundle carries

`scripts/release/bundle-shell-macos.sh` calls `scripts/release/licenses.sh`, which writes `Contents/Resources/licenses/`:

| File | What | From |
| --- | --- | --- |
| `index.html` | A page linking the rest | `scripts/release/licenses_page.py` |
| `source.html` | Where the source of tandem, CEF, Chromium, FFmpeg and adblock-rust is, for this build's versions | `licenses_page.py`, from CEF's `include/cef_version.h` and `Cargo.lock` |
| `LICENSE.txt`, `NOTICE.txt` | tandem itself | The repo root |
| `chromium.html` | Chromium and every project it includes, FFmpeg, ICU and V8 among them | `CREDITS.html` in the CEF distribution |
| `cef.txt` | The Chromium Embedded Framework, BSD 3-clause | `LICENSE.txt` in the CEF distribution, kept in `apps/tandem-shell/bundle/licenses/`, since `cef-dll-sys` does not unpack it |
| `rust.html` | Every Rust crate in `tandem-shell` and `tandem-mcp` | cargo-about, with `about.toml` |
| `lgpl-2.1.txt` | The LGPL 2.1, FFmpeg's license | `apps/tandem-shell/bundle/licenses/`, copied from FFmpeg's `COPYING.LGPLv2.1` |
| `v8.txt` | How V8 reaches the app, through the `v8` crate | `apps/tandem-shell/bundle/licenses/` |
| `easylist.txt` | EasyList and EasyPrivacy, CC BY-SA 3.0 | `apps/tandem-shell/bundle/licenses/` |
| `fonts.txt` | Geist and Geist Mono, SIL Open Font License 1.1 | `apps/tandem-shell/bundle/Fonts/OFL-geist.txt`, which also sits next to the fonts in `Contents/Resources/Fonts` |
| `sparkle.txt` | Sparkle, MIT, with the licenses of the code it includes | `LICENSE` in the Sparkle release, only in builds with updates |

Settings, Updates ends with "Open source licenses". It leaves settings and opens `index.html` in a tab. The model is `crates/tandem-ui-mac/src/model/licenses.rs`.

The app bundles Geist and Geist Mono in `Contents/Resources/Fonts`, with their OFL text beside them. The fonts in `site/src/fonts/` are the website's.

Nothing else sits in `Contents/Frameworks` or `Contents/Resources`: the CEF framework, the helper apps, Sparkle in builds with updates, the icon, the fonts and these licenses.

## Rust crates

`about.toml` lists the licenses accepted. They are all permissive. cargo-about checks every crate in the two shipped binaries, for the macOS target, without build or dev dependencies. A crate under any other license, or one whose license text it cannot find, fails `just licenses-check`, which `just ci` runs when a branch changes dependencies, and fails a release bundle.

Debug bundles skip the Rust crates, which take cargo-about about 30 seconds. `TANDEM_LICENSES_RUST=1 just bundle-shell` includes them.

cargo-about installs itself on first use. To install it by hand: `cargo install cargo-about --locked --features cli`.

When a new crate fails the check, don't add its license to `accepted`. Ask the human. If they allow it, add it for that crate alone, as `[crate-name] accepted = [...]`, with the reason.

## Chromium's credits page

Type `chrome://credits` in the address bar to see Chromium's credits page. Agents cannot open it, as with every `chrome://` page. `about:credits` is blocked by Chromium and shows a blank page. The bundled `chromium.html` is the same page.

## Patches from Ardia

CEF patches `0023` to `0025` come from [Ardia](https://github.com/ardia-browser/ardia). Its `NOTICE` puts Ardia's own files under the Apache License 2.0, copyright 2026 Mantra Patel. The whole Ardia app is GPL-3.0 because it builds on Helium. We took only patches Ardia wrote, and searched Helium for each. Each patch's note names the Ardia file and says what we changed, as section 4 of the license asks, and `NOTICE` credits Ardia. The license text is the one in `LICENSE.txt`.

Before taking another, check its header and its history. Leave out anything that comes from Helium. See [Ardia's Chromium patches](research/ardia-patches.md).

## Source for each release

Some of what tandem ships is under copyleft licenses that ask for its source to be available to users. `scripts/release/publish-macos.sh` runs `scripts/release/sources.sh`, which uploads four files to each GitHub release, next to `tandem.dmg`:

| File | What |
| --- | --- |
| `source-ffmpeg-chromium-<chromium>.tar.gz` | Chromium's copy of FFmpeg, at the `ffmpeg_revision` the Chromium tag's `DEPS` pins |
| `source-cef-<cef>.tar.gz` | CEF at the commit in the shipped build's `cef_version.h` |
| `source-cef-patches-<cef>.tar.gz` | `build-cef-codecs.sh` and `cef-patches/`, how tandem built that CEF |
| `source-adblock-<version>.crate` | adblock-rust from crates.io, checked against the checksum in `Cargo.lock` |

The script stops if Chromium's FFmpeg config for macOS arm64 is not LGPL 2.1 or later, if it decodes H.264, HEVC or AAC, or if the framework is not our build that decodes them through macOS. For CEF 156.0.31 the files come to about 23 MB.

The app's `source.html` names these files, links the Chromium tag and the CEF commit, and says how to swap in a rebuilt framework. tandem's own source is this repo, tagged per release.

## Decisions

These were the open questions before the first public release. They are decided as below, as of 4 December 2026. This is a reading of the licenses, not legal advice. Where a lawyer would help, it says so.

### adblock-rust under MPL-2.0

Decided: shipping is fine, with what is in place.

[MPL-2.0](https://www.mozilla.org/en-US/MPL/2.0/) is file-level copyleft. Section 3.2 lets the executable ship under other terms if the MPL files are "made available in Source Code Form" and recipients are told "how they can obtain a copy". tandem uses adblock-rust 0.13.6 from crates.io, unchanged, so:

- `source.html` and `NOTICE` tell users where the source is: crates.io, GitHub, and the `.crate` on each release.
- `rust.html` carries the MPL text, from the crate's own `LICENSE`.
- tandem's Apache-2.0 terms do not limit anyone's rights in the MPL files, which 3.2(b) asks.
- tandem's own files are not covered. MPL-2.0 is not "Incompatible With Secondary Licenses", and a larger work may combine it (section 3.3).

What would change it: patching adblock-rust's files, through a fork or `[patch]`. The changed files must then be published under MPL-2.0, which this public repo and the release `.crate` would need to carry. `about.toml` still allows MPL-2.0 for the `adblock` crate alone.

### FFmpeg under LGPL 2.1

Decided: the release source files, `source.html`, `lgpl-2.1.txt` and the `NOTICE` line meet it. One part is a judgement call, below.

What ships. Our build of CEF 158.0.7 carries Chromium 158.0.8127.108. Its FFmpeg is Chromium's fork at revision `42a2a7a2b2ceb0b1554af1e99a8cdaae189404bb` ([DEPS](https://chromium.googlesource.com/chromium/src/+/refs/tags/158.0.8127.108/DEPS)). The config for this build is `chromium/config/Chromium/mac/arm64/config.h` in [Chromium's FFmpeg](https://chromium.googlesource.com/chromium/third_party/ffmpeg/+/42a2a7a2b2ceb0b1554af1e99a8cdaae189404bb/chromium/config/Chromium/mac/arm64/config.h). It says `FFMPEG_LICENSE "LGPL version 2.1 or later"`, with no `--enable-gpl` or `--enable-nonfree`. Chromium sets `is_component_ffmpeg = is_component_build` in `ffmpeg_options.gni`, so in a release build FFmpeg is linked into the `Chromium Embedded Framework` binary, not a library of its own. That binary is itself a dynamic framework, which `tandem-shell` loads.

What [LGPL 2.1](https://www.gnu.org/licenses/old-licenses/lgpl-2.1.html) asks, and how tandem meets it:

| Section | Asks | tandem |
| --- | --- | --- |
| 4 | Object code ships with its source, or "equivalent access to copy the source code from the same place" | The FFmpeg source goes up with each release, on the same GitHub release as `tandem.dmg` |
| 6 | "Prominent notice" that the library is used and under the LGPL | `NOTICE` and `source.html` say so, in the words FFmpeg's checklist suggests |
| 6 | "Supply a copy of this License" | `lgpl-2.1.txt`, and the FFmpeg entry in `chromium.html` |
| 6 | Terms that "permit modification of the work for the customer's own use and reverse engineering" | tandem is Apache-2.0 and has no EULA. Never add terms that forbid reverse engineering |
| 6(a), 6(d) | The means to rebuild with a changed library: the work's source or objects, so the user can relink | The framework's whole source is public: the CEF commit, also on each release, and the Chromium tag. tandem's own code links the framework dynamically, which is 6(b) |

Signing. LGPL 2.1 has no clause on installation keys. That clause is in GPLv3 and LGPLv3, section 6 "Installation Information". A user who swaps the framework breaks tandem's signature, and can sign the app again ad hoc on their own Mac, as `source.html` shows. `codesign --force` without `--options runtime` drops the hardened runtime and its library validation, and a local build is not quarantined, so Gatekeeper and notarization do not apply. It runs as a development build does, without passkeys. If an LGPLv3 or GPLv3 component ever ships, this needs another look.

Against [FFmpeg's checklist](https://ffmpeg.org/legal.html), which is advice, not the license: no GPL or nonfree parts, source hosted with the binary, the notice, no reverse engineering ban, the name spelled right. The item tandem does not meet is "use dynamic linking". FFmpeg sits inside the CEF framework, as in every Chrome and CEF build. Electron splits it out as `libffmpeg.dylib` and publishes an `ffmpeg-*.zip` per platform on [its releases](https://github.com/electron/electron/releases). CEF has no such option for its official build.

The judgement call: the framework also holds Chromium, whose own LGPL parts, mainly Blink's files from WebKit, sit under the same terms. tandem points to Google's public tag for Chromium's source rather than hosting it, since Chromium's full source is many gigabytes and tandem does not change it. Chrome, CEF apps and Electron apps do the same. Vivaldi, which changes Chromium, hosts [its full source](https://vivaldi.com/source/). The strictest reading of "same place" would have tandem mirror Chromium's source too. The risk is low. The cheap fix, if it is ever needed, is a written offer in `source.html` with a contact address, valid three years, as Section 6(c) allows.

Decided 2026-12-05: point to Google's tag, as the open source Chromium browsers do. Open source browsers built on Chromium publish their own changes and point to upstream Chromium for the rest. None of them mirrors Chromium's source with each release. [Brave](https://github.com/brave/brave-core) publishes brave-core and syncs Chromium from upstream at build time. [Helium](https://github.com/imputnet/helium) publishes its patches on top of ungoogled-chromium, and its macOS releases ship from [helium-macos](https://github.com/imputnet/helium-macos) on GitHub Releases. tandem changes Chromium only by a few small patches, which each release carries, so it has less to publish than either. If anyone asks for the exact Chromium or FFmpeg source of a release, send it, and add the written offer then.

How Spotify's desktop app handles this was not checked.

### H.264 and AAC

Decided 2026-12-05: tandem ships no patented decoder of its own. It plays H.264 and AAC by handing them to macOS, through VideoToolbox and AudioToolbox, as Firefox and Safari do on a Mac. Apple licenses those decoders for macOS.

Releases ship our CEF build (`docs/cef-codecs.md`), with Chromium's FFmpeg branding. Its decoder list, `libavcodec/codec_list.c` in the config above, is FLAC, MP3, Vorbis, Opus and PCM. MP3's patents have expired. FLAC, Vorbis and Opus are royalty free. Video is VP8 and VP9 through libvpx and AV1 through dav1d, not FFmpeg. H.264 goes to VideoToolbox and AAC to AudioToolbox. The build has no OpenH264. `sources.sh` checks the decoder list on every release, and refuses a framework that is not this build.

One remaining note: Sisvel runs pools that claim patents on VP9 and AV1. Every browser ships them, and those pools have so far gone after device makers. Not a blocker.

What our build changes:

- tandem builds the framework itself, with a small Chromium patch. The FFmpeg config is unchanged, so the steps above stay. The source to offer is the CEF commit, the Chromium tag, and `build-cef-codecs.sh` with its patches. Since this repo is private for now, each release also carries the script and patches as `source-cef-patches-<cef>.tar.gz`.
- Chromium's own H.264 and AAC code ships: its MP4, ADTS and MPEG-2 TS parsers, and the H.264 header parsing and reference tracking that feeds VideoToolbox. It reconstructs no pixels and decodes no sound. Whether that, or the container formats, reaches a patent pool is a legal question, listed in [Apple decoders](research/apple-decoders.md). tandem follows the Firefox model.
- An older build of ours, with `ffmpeg_branding=Chrome`, ships FFmpeg's H.264 and AAC decoders. Never release one. `release-macos.sh` and `sources.sh` refuse it.

### Widevine

Decided 2026-12-05: Widevine is off for now. tandem neither downloads nor runs the CDM.

tandem does not ship the Widevine CDM. Chromium's component updater downloads it from Google at run time, so tandem does not distribute it, and there is nothing to put in the bundle or NOTICE. But using it is the question. The `LICENSE` file that comes with the downloaded CDM says: "You may not use, modify, sell, or otherwise distribute the Software without a separate license agreement with Google. The Software is not open source software." It points to [widevine.com](https://www.widevine.com/) for a license.

Brave, Vivaldi, Opera and Microsoft Edge hold Widevine agreements. The same agreement also brings the VMP certificate that Spotify and Netflix need ([media](media.md)).

So tandem keeps the CDM out until it has an agreement. `crates/tandem-engine-cef/src/widevine.rs` puts a link to nowhere where Chromium would keep it, so Chromium never registers the component. A copy an earlier build downloaded is removed at launch. The rest of the component updater stays on, so certificate revocation and Certificate Transparency lists stay fresh. Sites that need Widevine say their own "not supported" message. `TANDEM_WIDEVINE=1` lets the download back in, for `just media-test --suite drm`.

We plan to apply to Google for a Widevine agreement in the future. It also brings VMP, so Spotify and Netflix would play, along with Vimeo videos served only with Widevine. Then delete `widevine.rs` and sign the CDM in the release script. See [media](media.md).

### EasyList and EasyPrivacy

Decided: CC BY-SA 3.0 asks nothing of tandem's own code.

`easylist.txt` gives the attribution, the license and its URL. The [CC BY-SA 3.0 legal code](https://creativecommons.org/licenses/by-sa/3.0/legalcode) says, in section 1, that a Collection, which holds the work "in unmodified form along with one or more other contributions", "will not be considered an Adaptation". ShareAlike reaches Adaptations only. Section 3 allows "such modifications as are technically necessary to exercise the rights in other media and formats", which covers compiling the lists into adblock-rust's form. Even read as an Adaptation, ShareAlike would cover the lists, not tandem's code, and the lists already sit unchanged, under their license, in `crates/tandem-adblock/lists/`.

## Notes

- **V8's own notice.** The `v8` crate ships no license file of its own, so `rust.html` shows the MIT text without a copyright line. V8 and its libraries are covered by Chromium's credits, which list the same projects, at Chromium's versions rather than the crate's.
- **Other copyleft in Chromium's credits.** `chromium.html` lists every project Chromium can include, on any platform, so it names some LGPL and MPL projects that a Mac build does not ship, such as GTK and libsecret. The ones in a Mac build, mainly Blink's files from WebKit under the LGPL 2 or later, are covered by Chromium's public source, as for FFmpeg above.
