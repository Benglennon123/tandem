# Licenses

What third-party software the app ships, where its licenses come from, and how they reach users. tandem's own code is under the Apache License 2.0, in `LICENSE` and `NOTICE`.

## What the bundle carries

`scripts/release/bundle-shell-macos.sh` calls `scripts/release/licenses.sh`, which writes `Contents/Resources/licenses/`:

| File | What | From |
| --- | --- | --- |
| `index.html` | A page linking the rest | `scripts/release/licenses_page.py` |
| `LICENSE.txt`, `NOTICE.txt` | tandem itself | The repo root |
| `chromium.html` | Chromium and every project it includes, FFmpeg, ICU and V8 among them | `CREDITS.html` in the CEF distribution |
| `cef.txt` | The Chromium Embedded Framework, BSD 3-clause | `LICENSE.txt` in the CEF distribution, kept in `apps/tandem-shell/bundle/licenses/`, since `cef-dll-sys` does not unpack it |
| `rust.html` | Every Rust crate in `tandem-shell` and `tandem-mcp` | cargo-about, with `about.toml` |
| `v8.txt` | How V8 reaches the app, through the `v8` crate | `apps/tandem-shell/bundle/licenses/` |
| `easylist.txt` | EasyList and EasyPrivacy, CC BY-SA 3.0 | `apps/tandem-shell/bundle/licenses/` |
| `fonts.txt` | Geist and Geist Mono, SIL Open Font License 1.1 | `apps/tandem-shell/bundle/Fonts/OFL-geist.txt`, which also sits next to the fonts in `Contents/Resources/Fonts` |
| `sparkle.txt` | Sparkle, MIT, with the licenses of the code it includes | `LICENSE` in the Sparkle release, only in builds with updates |

Settings, Updates ends with "Open source licenses". It leaves settings and opens `index.html` in a tab. The model is `crates/tandem-ui-mac/src/model/licenses.rs`.

The app bundles Geist and Geist Mono in `Contents/Resources/Fonts`, with their OFL text beside them. The fonts in `site/src/fonts/` are the website's.

Nothing else sits in `Contents/Frameworks` or `Contents/Resources`: the CEF framework, the helper apps, Sparkle in builds with updates, the icon, the fonts and these licenses.

## Rust crates

`about.toml` lists the licenses accepted. They are all permissive. cargo-about checks every crate in the two shipped binaries, for the macOS target, without build or dev dependencies. A crate under any other license, or one whose license text it cannot find, fails `just licenses-check`, which `just ci` runs, and fails a release bundle.

Debug bundles skip the Rust crates, which take cargo-about about 30 seconds. `TANDEM_LICENSES_RUST=1 just bundle-shell` includes them.

cargo-about installs itself on first use. To install it by hand: `cargo install cargo-about --locked --features cli`.

When a new crate fails the check, don't add its license to `accepted`. Ask the human. If they allow it, add it for that crate alone, as `[crate-name] accepted = [...]`, with the reason.

## Chromium's credits page

`chrome://credits` does not open in tandem. Typed in the address bar it becomes a search, because the address bar only treats web, file, about, data, mailto and view-source input as URLs. `about:credits` is blocked by Chromium and shows a blank page. Agents can open neither. The bundled `chromium.html` is the same page.

## Open questions

These need a human decision, and maybe advice, before the first public release.

- **adblock-rust is MPL-2.0.** It is Brave's filter engine, behind `tandem-adblock`. MPL-2.0 is file-level copyleft: the binary may ship under other terms if the source of the MPL files stays available to users. NOTICE points at its source. `about.toml` allows it for that crate alone so builds run.
- **FFmpeg in Chromium is LGPL 2.1.** It is built into the CEF framework, which ships as a separate dynamic library, and Chromium's credits carry its license. Check that this meets the LGPL's terms for a signed app, such as offering the source of the FFmpeg version shipped.
- **H.264 and AAC.** Releases still use the official CEF build, without them. Shipping the codec build raises patent licensing questions. See [cef-codecs](cef-codecs.md).
- **Widevine.** The app does not ship the CDM. Chromium's component updater downloads it at run time, under Google's terms. Shipping VMP-signed builds needs an agreement. See [media](media.md).
- **V8's own notice.** The `v8` crate ships no license file of its own, so `rust.html` shows the MIT text without a copyright line. V8 and its libraries are covered by Chromium's credits, which list the same projects, at Chromium's versions rather than the crate's.
- **EasyList and EasyPrivacy.** The lists are offered under GPLv3 or CC BY-SA 3.0, and tandem uses CC BY-SA 3.0. `easylist.txt` gives the attribution and the license URL. Confirm that a compiled form of the lists counts as using them unchanged, and so needs no ShareAlike for tandem's own code.
