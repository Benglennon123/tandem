# Flags and release configuration

Every switch that changes what tandem does, where it is read, and what a release build does with it. The proposal for managing them is [ADR 0056](adr/0056-one-list-of-flags.md).

Audited 2026-12-04 at `eac615ed`. The list of variables lives in code, in `crates/tandem-core/src/flags.rs`, and the tables below are written from it.

## At a glance

- 7 product flags. All are off by default, apart from approvals, which are on. None has a Settings switch.
- 5 test switches that change behaviour, 10 dev hooks and 4 path overrides, all read by the app at launch.
- About 20 build and release inputs, read by `scripts/release/` and `option_env!`.
- Every switch is an environment variable. Each crate reads its own, but all are listed in `tandem_core::flags`, and every on-off one takes the same values.
- A shipped release honours every one of them when launched with them. `tandem-mcp` passes on every `TANDEM_*` variable it has when it starts the app. See [reachable in a release](#reachable-in-a-release).

## Every variable

The tables below are written from `crates/tandem-core/src/flags.rs`, the source of truth. Don't edit them here. Change the list, then run `just flags-doc`. `cargo test` fails when the code or a script reads a `TANDEM_*` variable the list does not name, when the list names one nothing reads, or when these tables are out of date.

On-off variables all read through `tandem_core::flags::Flag::is_on`: `1` turns one on and `0` turns it off. Any other value is read as unset, and the app logs a warning naming it at launch.

`TANDEM_PASSKEYS` is really a dev switch: the product gate is the entitlement, which only a signed build has. `TANDEM_APPROVALS` is a test switch that turns a safety feature off. Both are product flags here because they decide what the human sees.

`TANDEM_TYPE_SCRIPT` is the one hook that acts like a person: it opens pages in the human's window. `TANDEM_PROBE_DIR` writes pictures of tandem's own windows, tab titles included, to any folder.

`scripts/dev/dev-env.sh` sets the path overrides per worktree, so dev builds never share the human's everyday profile. Every test launcher sets `TANDEM_PROFILE`, `TANDEM_CEF_CACHE` and `TANDEM_SOCKET` to a temp folder.

Also built in: the cargo feature `cef`, which embeds Chromium and with it code mode, and `CEF_PATH`, which picks the CEF build. Releases use our CEF build, which decodes H.264 and AAC through macOS (ADR 0062). `TANDEM_MCP_TOOLS` appears only in ADR 0031, as the switch that was removed.

<!-- flags:start. Written by `just flags-doc` from tandem-core/src/flags.rs. -->

### Product flags

| Variable | What it does | Unset | Read in | ADR |
| --- | --- | --- | --- | --- |
| `TANDEM_RECIPES` | Recipes: saving a code mode script that worked and running it again without the model. | Off | `crates/tandem-recipes/src/lib.rs` | [0029](adr/0029-recipes-replay-a-task-without-the-model.md) |
| `TANDEM_ACCOUNT` | The tandem account: sign in through WorkOS, kept in the Keychain. | Off | `crates/tandem-account/src/lib.rs` | [0063](adr/0063-a-tandem-account-through-workos.md) |
| `TANDEM_TAILORS` | Tailors: the store, the review card, the page menu and the agent's tailor tools. | Off | `crates/tandem-tailors/src/lib.rs` | [0052](adr/0052-tailors-fit-a-site-to-you.md) |
| `TANDEM_WEB_PANELS` | Web panels: the icons, menu items, commands and panel pages. | Off | `crates/tandem-settings/src/panels.rs` | [0049](adr/0049-web-panels.md) |
| `TANDEM_PICTURE_BOOK` | Every page shown keeps a picture of its screen on disk, and a page opened again shows it until the live page paints. | On | `apps/tandem-shell/src/picture_book/mod.rs` | [0072](adr/0072-seen-frames-are-kept-on-disk.md) |
| `TANDEM_PASSWORDS` | Saved passwords fill in the human's tabs, a sign-in offers to save, Settings > Passwords lists them, and Settings > Import brings passwords from other browsers. Off in every build, signed releases included, until the human turns them on. In a build not signed with a keychain access group the store's key is a constant, so use only made-up logins there. Needs CEF patches 0012 and 0014. | Off | `crates/tandem-engine-cef/src/passwords/mod.rs` | [0073](adr/0073-import-and-fill-saved-passwords.md) |
| `TANDEM_ONE_LIVE_PAGE` | Quiet background tabs unload after 120 s off screen, except the tab left last, pinned tabs, Essentials, calls and pages with unsent input. | On | `apps/tandem-shell/src/settings.rs` |  |
| `TANDEM_DISCARD_KEEPS_HISTORY` | An unloaded tab keeps its back and forward history: Chromium discards its page and keeps the browser, as Chrome's tab discarding does. Needs CEF patch 0009. | On | `crates/tandem-engine-cef/src/embed/discard.rs` |  |
| `TANDEM_PRERENDER_EARLY_PAINT` | A prerendered link lays out and paints at DOMContentLoaded, before the click, so its first frame after the click is cheaper. Needs CEF patch 0010. | Off | `crates/tandem-engine-cef/src/link_ahead/prerender.rs` | [0064](adr/0064-prerender-links-on-hover.md) |
| `TANDEM_GHOST_HISTORY` | Back and forward to a page the back/forward cache let go show its picture at once, from the picture book or as it was left scrolled, until it paints. Needs `TANDEM_PICTURE_BOOK` for pages left at their top. | On | `apps/tandem-shell/src/ghost_history.rs` |  |
| `TANDEM_SHARE_RENDERERS` | Up to 3 tabs of one site share a renderer process while it stays under 2 GB, so a crash or End reaches at most 3 tabs. Agents' tabs never share. Needs CEF patch 0011. | Off | `crates/tandem-engine-cef/src/share_renderers/mod.rs` |  |
| `TANDEM_PASSKEYS` | Forces the passkey bridge on without the entitlement. Requests then fail with `NotAllowedError`. A build signed with the entitlement has it on anyway. | Off | `apps/tandem-shell/src/passkeys.rs` | [0011](adr/0011-passwords-and-passkeys-through-the-system-manager.md) |
| `TANDEM_APPROVALS` | Agents ask before what cannot be undone. Test runs on fixture sites turn it off with `0`. | On | `apps/tandem-shell/src/agents.rs` | [0037](adr/0037-agents-ask-before-what-cannot-be-undone.md) |

### Test switches

| Variable | What it does | Unset | Read in | ADR |
| --- | --- | --- | --- | --- |
| `TANDEM_LOAD_AHEAD` | `0` stops the command bar loading its top match ahead. `lookup` and `warm` stop early, for measuring. | On | `crates/tandem-ui-mac/src/model/ahead.rs` | [0054](adr/0054-load-ahead-from-the-command-bar.md) |
| `TANDEM_CHROMIUM_SWITCHES` | Adds Chromium switches, such as `--show-fps-counter`, and merges feature lists with tandem's own. A build signed with a keychain access group ignores it. | None | `crates/tandem-engine-cef/src/switches.rs` |  |
| `TANDEM_MEMORY_PRESSURE` | Pretends macOS reports `warn` or `critical` memory pressure. | The kernel's level | `crates/tandem-memory/src/pressure.rs` |  |
| `TANDEM_WIDEVINE` | Lets Chromium download and run Google's Widevine CDM, for `just media-test --suite drm`. Off, tandem keeps it out. | Off | `crates/tandem-engine-cef/src/widevine.rs` |  |
| `TANDEM_UPLOAD_DIRS` | Adds folders an agent's `uploadFile` may read from. | Downloads and settings only | `crates/tandem-core/src/paths.rs` |  |
| `TANDEM_TELEMETRY` | `off` sends no usage or crash reports, as `DO_NOT_TRACK` does. A human may use it too. | Settings decide | `crates/tandem-telemetry/src/consent.rs` | [0021](adr/0021-telemetry-you-can-read-and-turn-off.md) |
| `TANDEM_LAUNCH_TAB_GAP_MS` | Waits between the tabs a launch opens, such as `5000,5000,65000`. | All at once | `apps/tandem-shell/src/chrome/launch_tabs.rs` |  |

### Dev hooks

| Variable | What it does | Unset | Read in | ADR |
| --- | --- | --- | --- | --- |
| `TANDEM_LAUNCH_BACKGROUND` | Launches without taking focus. | Off | `apps/tandem-shell/src/unattended.rs` |  |
| `TANDEM_KEY_TEST_DROP` | `this-mac` or `all`: deletes those copies of the test key at launch, for `password-key-check.py --icloud`. Only in a build made with `TANDEM_KEY_TEST`. It never touches another item. | Deletes nothing | `crates/tandem-engine-cef/src/keychain/test_key.rs` | [0073](adr/0073-import-and-fill-saved-passwords.md) |
| `TANDEM_PROBE_DIR` | Writes each window as a PNG, and `probe.json`, to this folder after launch. | No probe | `crates/tandem-ui-mac/src/mac/probe.rs` |  |
| `TANDEM_TYPE_SCRIPT` | Types each line of this file into the command bar and presses Return. | No probe | `crates/tandem-ui-mac/src/mac/controller/type_probe.rs` | [0054](adr/0054-load-ahead-from-the-command-bar.md) |
| `TANDEM_INSTANT_DRIVER` | Listens on this socket for the instant benchmark's acts: the command bar and switching tabs. | No driver | `crates/tandem-ui-mac/src/mac/controller/instant_driver.rs` |  |
| `TANDEM_BENCH_WINDOW` | Fixes the first window's size, such as `1280x820`, and keeps it out of the saved frame. | The saved frame | `crates/tandem-ui-mac/src/model/windows.rs` |  |
| `TANDEM_BENCH_FRONT_SECS` | Counts the app as in front for this many seconds, so idle relief waits. | 0 | `apps/tandem-shell/src/chrome/relief.rs` |  |
| `TANDEM_BENCH_OFF_SCREEN` | With a background launch, puts the first window far off screen instead of in front of other apps. | Off | `apps/tandem-shell/src/unattended.rs` |  |
| `TANDEM_BENCH_MINIMIZE_SECS` | Minimizes every window this many seconds after launch, behind other apps first. | Never | `apps/tandem-shell/src/unattended.rs` |  |
| `TANDEM_BENCH_DAY` | Runs a day of browsing from this script file. `just mem-day` writes it. | No script runs | `apps/tandem-shell/src/chrome/bench_day.rs` |  |
| `TANDEM_BENCH_TIME_SCALE` | Speeds the day script, the unload times and the unload check up this many times. | 1 | `apps/tandem-shell/src/chrome/bench_day.rs` |  |
| `TANDEM_BENCH_UNLOAD_AFTER_SECS` | Seconds off screen before a tab unloads, for one benchmark variant. 0 never unloads. | The setting | `apps/tandem-shell/src/chrome/bench_day.rs` |  |
| `TANDEM_BENCH_PRESSURE_AFTER_SECS` | Seconds off screen before a tab can unload under memory pressure. | 60 | `apps/tandem-shell/src/chrome/bench_day.rs` |  |
| `TANDEM_BENCH_SOON_AFTER_SECS` | Seconds off screen before a quiet tab unloads with `TANDEM_ONE_LIVE_PAGE`. | 120 | `apps/tandem-shell/src/chrome/bench_day.rs` |  |
| `TANDEM_BENCH_PRESSURE_MIN_MB` | Megabytes a tab must hold to unload under memory pressure. | 32 | `apps/tandem-shell/src/chrome/bench_day.rs` |  |
| `TANDEM_BENCH_BEHIND` | `1` makes every window transparent and click-through, and orders the first behind other apps. | Windows show | `crates/tandem-ui-mac/src/model/windows.rs` |  |
| `TANDEM_MEMORY_SAMPLE_SECS` | How often the memory sample is logged, in seconds. | 60 | `apps/tandem-shell/src/main.rs` |  |
| `TANDEM_RESPONSIVENESS_SESSION` | Runs this many rounds of the responsiveness benchmark's scripted session inside the app. | No session | `apps/tandem-shell/src/responsiveness/session.rs` |  |
| `TANDEM_RESPONSIVENESS_START` | Starts the scripted session once this file exists. | Starts after the delay | `apps/tandem-shell/src/responsiveness/session.rs` |  |
| `TANDEM_RESPONSIVENESS_DELAY_MS` | How long the scripted session waits before it starts, without a start file. | 3000 | `apps/tandem-shell/src/responsiveness/session.rs` |  |
| `TANDEM_RESPONSIVENESS_URL` | The page new tabs open during the scripted session. | `about:blank` | `apps/tandem-shell/src/responsiveness/session.rs` |  |

### Path overrides

| Variable | What it does | Unset | Read in | ADR |
| --- | --- | --- | --- | --- |
| `TANDEM_PROFILE` | The profile folder: settings, session, history and the rest. | `~/Library/Application Support/tandem` | `crates/tandem-core/src/paths.rs` |  |
| `TANDEM_CEF_CACHE` | Chromium's folder, which holds cookies and site storage. | `~/Library/Application Support/tandem/cef` | `apps/tandem-shell/src/main.rs` |  |
| `TANDEM_SOCKET` | The socket the app serves MCP on and `tandem-mcp` connects to. | `~/Library/Application Support/tandem/tandem.sock` | `crates/tandem-core/src/paths.rs` | [0005](adr/0005-one-app-hosts-the-mcp-server.md) |
| `TANDEM_APP` | The app `tandem-mcp` starts when none is running. | The app it sits in, else by bundle id | `apps/tandem-mcp-stdio/src/launch.rs` | [0005](adr/0005-one-app-hosts-the-mcp-server.md) |

### Build inputs

| Variable | What it does | Unset | Read in | ADR |
| --- | --- | --- | --- | --- |
| `TANDEM_WORKOS_CLIENT_ID` | The WorkOS client ID the tandem account signs in with. Public, not a secret. | The staging client | `crates/tandem-account/src/config.rs` | [0063](adr/0063-a-tandem-account-through-workos.md) |
| `TANDEM_KEY_TEST` | Names the Keychain item `tandem key test` instead of `tandem Safe Storage`, so a signed check never touches the human's key. Only a `--try` build takes it. | The real item | `crates/tandem-engine-cef/src/keychain/mod.rs` | [0073](adr/0073-import-and-fill-saved-passwords.md) |
| `TANDEM_TELEMETRY_KEY` | The PostHog project key. Without it a release build sends nothing. Debug builds never send. | Sends nothing | `crates/tandem-telemetry/src/consent.rs` | [0021](adr/0021-telemetry-you-can-read-and-turn-off.md) |
| `TANDEM_TELEMETRY_CHANNEL` | `release` marks every event from a build made for people to use. `just release` sets it. | Events say `dev` | `crates/tandem-telemetry/src/consent.rs` | [0021](adr/0021-telemetry-you-can-read-and-turn-off.md) |
| `TANDEM_TELEMETRY_HOST` | The PostHog host. | The EU host | `crates/tandem-telemetry/src/consent.rs` | [0021](adr/0021-telemetry-you-can-read-and-turn-off.md) |
| `TANDEM_VERSION` | `CFBundleShortVersionString` and the disk image's name. | `0.0.0` | `scripts/release/bundle-shell-macos.sh` |  |
| `TANDEM_BUILD` | `CFBundleVersion`. | The commit count | `scripts/release/bundle-shell-macos.sh` |  |
| `TANDEM_UPDATES` | `1` embeds Sparkle and writes the feed and key into `Info.plist`. Without it the app never updates. | Off | `scripts/release/bundle-shell-macos.sh` | [0023](adr/0023-releases-update-themselves-through-sparkle.md) |
| `TANDEM_SITE_URL` | The site in the feed URL. Fixed for every copy once a release ships. | Required with updates | `scripts/release/bundle-shell-macos.sh` | [0023](adr/0023-releases-update-themselves-through-sparkle.md) |
| `TANDEM_UPDATE_PUBLIC_KEY_FILE` | A throwaway public update key, for trying updates. | `apps/tandem-shell/sparkle-public-key` | `scripts/release/bundle-shell-macos.sh` | [0023](adr/0023-releases-update-themselves-through-sparkle.md) |
| `TANDEM_BUNDLE_ID` | The dev build's bundle id, from `dev-env.sh`. The disk image unsets it. | `com.tandem-browser.tandem` | `scripts/release/bundle-shell-macos.sh` | [0036](adr/0036-bundle-id.md) |
| `TANDEM_APP_NAME` | The dev build's name, from `dev-env.sh`. The disk image unsets it. | `tandem` | `scripts/release/bundle-shell-macos.sh` | [0016](adr/0016-dev-build-icon-and-dmg-packaging.md) |
| `TANDEM_APP_ICON` | The dev build's icon, from `dev-env.sh`. The disk image unsets it. | `AppIcon` | `scripts/release/bundle-shell-macos.sh` | [0016](adr/0016-dev-build-icon-and-dmg-packaging.md) |
| `TANDEM_PASSKEYS_ENTITLED` | `1` signs with the passkey entitlement and embeds the provisioning profile. | Off | `scripts/release/bundle-shell-macos.sh` | [0011](adr/0011-passwords-and-passkeys-through-the-system-manager.md) |
| `TANDEM_PROVISIONING_PROFILE` | The Developer ID provisioning profile. It grants the keychain access group, and the passkey entitlement. | Mock keychain. Required for a release and for passkeys | `scripts/release/sign-macos.sh` | [0073](adr/0073-import-and-fill-saved-passwords.md) |
| `TANDEM_SIGN_IDENTITY` | The Developer ID Application identity. | Ad hoc signing | `scripts/release/sign-macos.sh` | [0023](adr/0023-releases-update-themselves-through-sparkle.md) |
| `TANDEM_RELEASE_SIGN` | `1` signs for notarization. `release-macos.sh` sets it. | Off | `scripts/release/make-dmg-macos.sh` | [0053](adr/0053-hardened-runtime-entitlements-per-process.md) |
| `TANDEM_LICENSES_RUST` | `1` runs cargo-about for the Rust licenses. Release builds always do. | Off in debug builds | `scripts/release/licenses.sh` |  |

### Release inputs

| Variable | What it does | Unset | Read in | ADR |
| --- | --- | --- | --- | --- |
| `TANDEM_NOTARY_PROFILE` | The notarytool keychain profile. | Required | `scripts/release/release-macos.sh` | [0023](adr/0023-releases-update-themselves-through-sparkle.md) |
| `TANDEM_RELEASES_DIR` | Where every release's archive is kept, for deltas. | `~/Library/Application Support/tandem-releases` | `scripts/release/release-macos.sh` | [0023](adr/0023-releases-update-themselves-through-sparkle.md) |
| `TANDEM_UPDATE_KEY_FILE` | A private key file to sign the feed with instead of the keychain's. | The login keychain | `scripts/release/release-macos.sh` | [0023](adr/0023-releases-update-themselves-through-sparkle.md) |
| `TANDEM_SPARKLE_DIR` | Where Sparkle's tools are unpacked. | Under `~/Library/Caches/tandem` | `scripts/release/sparkle.sh` |  |
| `TANDEM_DMG_TOOLS` | Where the disk image tools are installed. | Under `~/Library/Caches/tandem` | `scripts/release/make-dmg-macos.sh` | [0016](adr/0016-dev-build-icon-and-dmg-packaging.md) |

### Dev tooling

| Variable | What it does | Unset | Read in | ADR |
| --- | --- | --- | --- | --- |
| `TANDEM_DEV_DIR` | Where `dev-env.sh` keeps this checkout's profile, socket and cache. | `~/Library/Application Support/tandem/dev/<checkout>` | `scripts/dev/dev-env.sh` |  |
| `TANDEM_DEV_SHARED` | `1` makes a dev build use the shared everyday defaults. | Off | `scripts/dev/dev-env.sh` |  |
| `TANDEM_DEV_FRESH` | `1` starts a dev profile signed out, instead of copying sign-ins from the everyday tandem. | Off | `scripts/dev/seed-dev-profile.sh` |  |
| `TANDEM_NO_SEED` | `1` skips seeding a worktree's `target/` from the main checkout. | Off | `scripts/dev/seed-target.sh` | [0039](adr/0039-line-tables-only-incremental-stays-on.md) |
| `TANDEM_DISK_FREE_GB` | Free space below which `clean-stale.sh` frees build folders. | 60 | `scripts/dev/clean-stale.sh` |  |
| `TANDEM_STALE_DAYS` | Days idle before a worktree's build folder counts as stale. | 3 | `scripts/dev/clean-stale.sh` |  |
| `TANDEM_SEED` | Seeds the session round trip test. | Random | `crates/tandem-ui-mac/tests/session_round_trip/main.rs` |  |
| `TANDEM_WRITE_PROFILE` | Writes the profile upgrade test's sample profile to this folder. | No profile written | `crates/tandem-ui-mac/tests/profile_upgrade.rs` |  |
| `TANDEM_BENCH_URL` | The fixture server the forms check uses. | `http://127.0.0.1:8740` | `scripts/check/forms-check.sh` |  |

<!-- flags:end -->

## Chromium switches

Set in code for every build, release included:

- `--use-mock-keychain`, in `tandem-engine-cef/src/runtime.rs`, in every build not signed with a keychain access group. Dev builds are such builds. A release signed with `TANDEM_PROVISIONING_PROFILE` keeps Chromium's key in the data protection keychain instead. See [ADR 0073](adr/0073-import-and-fill-saved-passwords.md).
- `--disable-features=MacAppCodeSignClone,UserMediaElement,UserMediaElementLegacy,GeolocationElement,WebAppInstallation,FedCm`, in `switches.rs`.
- `--enable-features=BackForwardCacheSize:cache_size/2`, in `switches.rs`.
- `--load-extension` with the helper and installed extensions.

Anything in `TANDEM_CHROMIUM_SWITCHES` is added on top, except in a build with the real key, which takes none.

`--no-sandbox` turns Chromium's sandbox off in a dev build only, to tell whether the sandbox breaks something. A helper signed with the hardened runtime, as in every release, refuses to run with it. See [ADR 0075](adr/0075-chromiums-sandbox-is-on.md).

## Settings-file switches

`settings.json` holds the human's own choices, each with a control in Settings. These are settings, not flags: they stay after a feature ships.

| Section | Switch | Default |
| --- | --- | --- |
| `tabs` | `unload_idle`, `unload_after_minutes`, `auto_archive`, `keep_closed`, `auto_picture_in_picture` | On, with set times |
| `updates` | `automatic` | On |
| `telemetry` | `usage`, `crash_reports` | On |
| `blocking` | `ads_and_trackers` | On |
| `replay` | `frames` | On |
| `agents` | `keep_history` | On |
| `links` | `from_other_apps` | Quick window |

One flag hides in here. `PanelSettings::enabled` is `#[serde(skip)]` and set at launch from `TANDEM_WEB_PANELS`. It is never saved.

## What a release build has today

A build from `just release` has:

- On: approvals, ad and tracker blocking, code mode, telemetry (if built with the key), Sparkle updates, the fixed Chromium switches above, and Chromium's key in the data protection keychain. Release 0.1.0 shipped on the mock keychain. `just release` now refuses to.
- On only with the entitlement: passkeys. Apple has not granted it, so passkeys are off.
- Off, behind a flag: recipes, tailors, extensions, web panels, load ahead.
- Present but idle: every test switch and dev hook above. They do nothing unless the variable is set.

A trial build from `just dmg` is the same, without Sparkle and without notarization.

## Reachable in a release

A shipped app reads the same variables as a dev build. There is no release check on any of them. An app opened from the Dock or Finder gets no `TANDEM_*` variables, but four routes give it some:

1. `open --env NAME=value -a tandem`, or running the binary from a terminal.
2. `launchctl setenv`, which reaches every app launched after it.
3. `tandem-mcp` starting the app when it is not running. `app_env` in `apps/tandem-mcp-stdio/src/launch.rs` passes on every `TANDEM_*` variable in its own environment. An agent's MCP config, or the shell that started the agent, can set them.
4. A script that launches the app for a check, as the test launchers do.

Routes 1 and 2 need the human. Route 3 needs only whatever wrote the agent's environment. That matters for three switches, because with them the human's own profile and sign-ins would be in play:

| Switch | Effect on the human's profile |
| --- | --- |
| `TANDEM_APPROVALS=0` | Agents send, delete and buy without asking. ADR 0037's guard is gone |
| `TANDEM_CHROMIUM_SWITCHES` | `--remote-debugging-port` gives any local process full DevTools control of every tab, past the broker |
| `TANDEM_UPLOAD_DIRS` | Widens the folders an agent may upload from |

The rest are harmless in a release. Prototype flags turn on code that was reviewed. Dev hooks write files or set timings. `TANDEM_TYPE_SCRIPT` opens pages in the human's window, and `TANDEM_PROBE_DIR` writes window pictures, so they are worth closing too.

Should they be reachable? Test runs need them, and every test run uses a temp profile and CEF cache. Nothing needs them on the human's everyday profile. ADR 0056 proposes honouring them only when both `TANDEM_PROFILE` and `TANDEM_CEF_CACHE` are set, and having `tandem-mcp` pass on only the variables marked for it.

## How a release is made

All of it runs on the release Mac by a human. CI builds and tests on Linux and macOS, and never builds a bundle, signs or publishes.

1. One time: Developer ID certificate, notarytool profile `tandem`, `just update-keys`, and the exports in `~/.zshrc` listed in `releasing.md` in the private tandem-notes repo.
2. `just release <version>` runs `scripts/release/release-macos.sh`. It needs a clean tree, an untagged version and `TANDEM_PROVISIONING_PROFILE`. It calls `make-dmg-macos.sh` with `TANDEM_UPDATES=1`, `TANDEM_RELEASE_SIGN=1` and our CEF build from `~/.local/share/cef-codecs`, which calls `bundle-shell-macos.sh --release` then `sign-macos.sh`.
3. `check-keychain-signing.sh` checks that the signed app holds the keychain access group and the profile. The disk image is signed, notarized with `notarytool --wait` and stapled, and the app is stapled.
4. The app is zipped into `TANDEM_RELEASES_DIR`. Sparkle's `generate_appcast` writes deltas from the last three releases and signs `appcast.xml` with the key in the login keychain.
5. The commit is tagged `v<version>`. Nothing leaves the Mac.
6. By hand: `git push origin v<version>`, then `just publish <version>`, which uploads to GitHub Releases in `TANDEM_RELEASES_REPO`, feed last.
7. Copies out there check `https://tandem-browser.com/appcast.xml` once a day. The site, on Vercel, redirects it to GitHub's latest release through `RELEASES_URL`.

`just release 0.0.0 --try` signs and notarizes without a tag, archive or feed. It works without the profile, on the mock keychain. With one it gets the same checks as a release. `--unsigned` signs ad hoc, for trying updates on this Mac.

### What is manual, and what could go wrong

- The exports live in one person's `~/.zshrc`. A second release Mac, or a new shell, has to rebuild them from the doc.
- `RELEASES_URL` on Vercel is set by hand, after the first `just publish`. Until it is, `/appcast.xml` answers 503 and release builds find nothing.
- The release benchmark has never run, so no cost claim may ship with a release.
- No release check runs on the built app's environment handling. See above.

## Not ready yet

What blocks each gated feature from turning on, from its ADR, docs and branches.

| Feature | Built | Blocks turning it on |
| --- | --- | --- |
| Load ahead | Warm and load, measured in `ahead-test.sh` | Guard rails, in another thread: a `Sec-Purpose: prefetch;prerender` header, holding back dialogs, popups and permission prompts in a page loaded ahead, and skipping under memory pressure or on battery. Then the human judges the feel and watches for sites that act on a load nobody opened. 6 of 22 loads in a real session were not opened |
| Web panels | Panels, modes, menus, commands | A Settings switch and controls, which ADR 0049 says come when panels leave the prototype. Each window loads its own copy of a panel. Agents cannot see panels, by design for now |
| Tailors | Store, review card, lint, page menu, agent tools | The human's judgement after daily use. ADR 0052's risks: tailors that break sites or hide what is needed later, and CSS that can flash once on a tab opened before an edit |
| Extensions | Step 1 of 4: install from the Web Store, helper extension, updates at launch | Step 2, an Extensions pane and buttons and popups, needs brand work first. Step 3, a CEF patch for the `tabs` and `windows` APIs. Step 4, the agent guard that keeps agents out of `chrome-extension://` frames, which must ship before any password manager. Chromium's own CRX fetch never finishes, cause unknown |
| Recipes | Save, approve, replay, the bench phases | Kept behind the flag on purpose as a prototype. Needs a Settings pane for approval, which goes through `tandem-mcp recipes approve` today, and works only with code mode |
| Passkeys | The bridge, signing with the entitlement | Apple granting the entitlement, then a test on a signed build. Every passkey use in an agent tab must show the macOS sheet |
| Real keychain | The switch by signature, the item's name, the signing step and CEF patch 0013. See [ADR 0073](adr/0073-import-and-fill-saved-passwords.md), "The store's key" | A line in the release notes: the first release with it signs people out of their sites once. `just release` refuses a real release without the provisioning profile. Any build without it is on the mock keychain |
| Passwords | Fill, save, import and the passwords page, behind `TANDEM_PASSWORDS` in every build. See [ADR 0073](adr/0073-import-and-fill-saved-passwords.md), decision 8 | The hand checks of [ADR 0075](adr/0075-a-passwords-page.md). Then `passwords::enabled()` turns them on in builds with the real key |

## Findings

1. There was no single list. Now `crates/tandem-core/src/flags.rs` is one, checked by `cargo test` against the code, the scripts and this doc.
2. Values differed: `1` only for extensions, passkeys and background, `1`, `true` or `on` for recipes, tailors and panels, `off` only for approvals. They now all take `1` or `0`, through `Flag::is_on`, and the app warns at launch about any other value. Load ahead keeps its own modes, and telemetry its own opt-out.
3. Three switches would let something outside the human turn off a safety feature on the human's own profile, through `tandem-mcp`. See [reachable in a release](#reachable-in-a-release).
4. The mock keychain shipped in release 0.1.0, against its own comment and the README. `just release` now refuses to build without the profile that replaces it.
5. A release can ship without telemetry by mistake.
6. All seven ADRs behind the product flags are still "proposed", including approvals, which is on. Their status does not say whether the feature has shipped.
7. No feature has a way to be tried by a person outside a terminal. Someone who does not use one cannot turn on panels or load ahead.
