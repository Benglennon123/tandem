# Flags and release configuration

Every switch that changes what tandem does, where it is read, and what a release build does with it. The proposal for managing them is [ADR 0055](adr/0055-one-list-of-flags.md).

Audited 2026-12-04 at `eac615ed`, from `git grep -ohE 'TANDEM_[A-Z0-9_]+' | sort -u`. When you add, flip or remove a switch, change its row here in the same commit.

## At a glance

- 7 product flags. All are off by default, apart from approvals, which are on. None has a Settings switch.
- 5 test and measurement switches that change behaviour, 4 path overrides and 8 dev hooks, all read by the app at launch.
- About 20 build and release inputs, read by `scripts/release/` and `option_env!`.
- Every switch is an environment variable. Each crate reads its own, and they accept different values.
- A shipped release honours every one of them when launched with them. `tandem-mcp` passes on every `TANDEM_*` variable it has when it starts the app. See [reachable in a release](#reachable-in-a-release).

## Product flags

Features waiting to ship, plus the one safety feature that is on. All are read once at launch.

| Variable | Gates | Default | Values that turn it on | Read in | ADR |
| --- | --- | --- | --- | --- | --- |
| `TANDEM_RECIPES` | Recipes: `save_recipe`, `run_recipe`, the store in `<profile>/recipes/` | Off | `1`, `true`, `on` | `tandem-recipes/src/lib.rs`, used in `apps/tandem-shell/src/agents.rs` | [0029](adr/0029-recipes-replay-a-task-without-the-model.md) |
| `TANDEM_TAILORS` | Tailors: the store, review card, page menu, agent `previewTailor` and `proposeTailor` | Off | `1`, `true`, `on` | `tandem-tailors/src/lib.rs`, used in `apps/tandem-shell/src/tailors.rs` and `tandem-engine-cef/src/context_menu.rs` | [0052](adr/0052-tailors-fit-a-site-to-you.md) |
| `TANDEM_EXTENSIONS` | Chrome extensions from the Web Store, the helper extension, "Add extension to tandem" | Off | `1` only | `tandem-extensions/src/lib.rs`, used in `apps/tandem-shell/src/extensions.rs` | [0047](adr/0047-extensions-run-in-alloy-tabs.md) |
| `TANDEM_WEB_PANELS` | Web panels: icons, menu items, commands, panel pages | Off | `1`, `true`, `on` | `tandem-settings/src/panels.rs`, set on `PanelSettings::enabled` in `apps/tandem-shell/src/settings.rs` | [0049](adr/0049-web-panels.md) |
| `TANDEM_LOAD_AHEAD` | Warming and loading the command bar's top match | Off | `1`, `true`, `on`. `lookup` and `warm` stop early, for measuring | `tandem-ui-mac/src/model/ahead.rs`, read in `mac/controller/ahead.rs` | [0054](adr/0054-load-ahead-from-the-command-bar.md) |
| `TANDEM_PASSKEYS` | Forces the passkey bridge on without the entitlement. Requests then fail with `NotAllowedError` | Off. On by itself in a build signed with the entitlement | `1` only | `apps/tandem-shell/src/passkeys.rs` | [0011](adr/0011-passwords-and-passkeys-through-the-system-manager.md) |
| `TANDEM_APPROVALS` | Turns off agent approvals for what cannot be undone | On | `off` turns it off. Anything else leaves it on | `apps/tandem-shell/src/agents.rs` | [0037](adr/0037-agents-ask-before-what-cannot-be-undone.md) |

`TANDEM_PASSKEYS` is really a dev switch: the product gate is the entitlement, which only a signed build has. `TANDEM_APPROVALS` is a test switch that turns a safety feature off. Both are listed here because they decide what the human sees.

## Test and measurement switches

They change behaviour, so a run can try something no real launch would do. None is meant for a human.

| Variable | What it does | Read in | Used by |
| --- | --- | --- | --- |
| `TANDEM_CHROMIUM_SWITCHES` | Adds Chromium switches to the browser process, such as `--show-fps-counter`. Merges `--enable-features` and `--disable-features` with tandem's own | `tandem-engine-cef/src/switches.rs` | The human, by hand. `just mem-bench` variants. ADR 0047's spike |
| `TANDEM_MEMORY_PRESSURE` | Pretends macOS reports `warn` or `critical` memory pressure | `tandem-memory/src/pressure.rs` | Background runs of tab unloading |
| `TANDEM_UPLOAD_DIRS` | Adds folders an agent's `uploadFile` may read from | `tandem-core/src/paths.rs`, checked by the broker's `UploadPolicy` | `bench/runner` |
| `TANDEM_TELEMETRY` | `off` sends nothing, as does `DO_NOT_TRACK`. A human may use it too | `tandem-telemetry/src/consent.rs` | Every test launcher |
| `TANDEM_LAUNCH_TAB_GAP_MS` | Waits between the tabs a launch opens, such as `5000,5000,65000` | `apps/tandem-shell/src/chrome/launch_tabs.rs` | `just mem-bench` |

## Path overrides

| Variable | Default | Read in |
| --- | --- | --- |
| `TANDEM_PROFILE` | `~/Library/Application Support/tandem` | `tandem-core/src/paths.rs` |
| `TANDEM_CEF_CACHE` | `~/Library/Application Support/tandem/cef`. Chromium's cookies and storage live here | `apps/tandem-shell/src/main.rs` |
| `TANDEM_SOCKET` | `<profile>/tandem.sock` | `tandem-core/src/paths.rs`, and `tandem-mcp` |
| `TANDEM_APP` | The app `tandem-mcp` sits in, else bundle id lookup | `apps/tandem-mcp-stdio/src/launch.rs` |

`scripts/dev/dev-env.sh` sets the first three per worktree, so dev builds never share the human's everyday profile. Every test launcher sets all three to a temp folder.

## Dev hooks

Hooks for checks and timing that run with nobody at the Mac. They change nothing a human would notice except where noted.

| Variable | What it does | Read in | Used by |
| --- | --- | --- | --- |
| `TANDEM_LAUNCH_BACKGROUND` | `1` launches without taking focus | `apps/tandem-shell/src/unattended.rs` | Every background run |
| `TANDEM_PROBE_DIR` | Writes each window as a PNG plus `probe.json` to the folder, 2.5 s after launch | `tandem-ui-mac/src/mac/probe.rs` | `just visual-check` |
| `TANDEM_TYPE_SCRIPT` | Types lines from a file into the command bar and presses Return, then closes the tab | `tandem-ui-mac/src/mac/controller/type_probe.rs` | `scripts/dev/ahead-test.sh` |
| `TANDEM_BENCH_WINDOW` | Fixes the first window's size, and keeps it out of the saved frame | `tandem-ui-mac/src/mac/window_frame.rs` | `just mem-bench` |
| `TANDEM_BENCH_FRONT_SECS` | Counts the app as in front for this long, so idle relief waits | `apps/tandem-shell/src/chrome/relief.rs` | `just mem-bench` |
| `TANDEM_MEMORY_SAMPLE_SECS` | How often the memory sample is logged. Default 60 | `apps/tandem-shell/src/main.rs` | `just mem-bench`, `ahead-test.sh` |
| `TANDEM_SEED` | Seeds the session round trip test | `tandem-ui-mac/tests/session_round_trip/main.rs` | `cargo test` only |
| `TANDEM_BENCH_URL` | The fixture server for the forms check | `scripts/check/forms-check.sh` | Script only |

`TANDEM_TYPE_SCRIPT` is the one that acts like a person: it opens pages in the human's window. `TANDEM_PROBE_DIR` writes pictures of tandem's own windows, tab titles included, to any folder.

## Build inputs

Read when the app is built. A shipped app cannot change them.

| Variable | What it sets | Read in |
| --- | --- | --- |
| `TANDEM_TELEMETRY_KEY` | The PostHog project key. Without it a release build sends nothing. Debug builds never send | `option_env!` in `tandem-telemetry/src/consent.rs` |
| `TANDEM_TELEMETRY_HOST` | The PostHog host. Default the EU host | Same |
| `TANDEM_VERSION` | `CFBundleShortVersionString`, the image name. Default `0.0.0` | `bundle-shell-macos.sh`, `make-dmg-macos.sh` |
| `TANDEM_BUILD` | `CFBundleVersion`. Default the commit count | `bundle-shell-macos.sh` |
| `TANDEM_UPDATES` | `1` embeds Sparkle and writes `SUFeedURL` and `SUPublicEDKey`. Without them the app never updates | `bundle-shell-macos.sh`, set by `release-macos.sh` |
| `TANDEM_SITE_URL` | The site in `SUFeedURL`. Fixed for every copy once shipped | `bundle-shell-macos.sh`, `release-macos.sh` |
| `TANDEM_UPDATE_PUBLIC_KEY_FILE` | A throwaway public key, for trying updates | `bundle-shell-macos.sh` |
| `TANDEM_BUNDLE_ID`, `TANDEM_APP_NAME`, `TANDEM_APP_ICON` | The dev build's identity, from `dev-env.sh`. `make-dmg-macos.sh` unsets them | `bundle-shell-macos.sh` |
| `TANDEM_PASSKEYS_ENTITLED`, `TANDEM_PROVISIONING_PROFILE` | Signs with the passkey entitlement and embeds the profile | `bundle-shell-macos.sh`, `sign-macos.sh` |
| `TANDEM_SIGN_IDENTITY`, `TANDEM_RELEASE_SIGN` | Developer ID signing for notarization | `make-dmg-macos.sh`, `sign-macos.sh` |
| `TANDEM_LICENSES_RUST` | `1` runs cargo-about. Release builds always do | `licenses.sh` |
| `CEF_PATH` | Which CEF. Releases use the official build without H.264 and AAC | `build.rs`, `release-macos.sh` |
| Cargo feature `cef` | Embeds Chromium, and with it code mode (`tandem-mcp/code-mode`). Every bundle has it | `apps/tandem-shell/Cargo.toml` |

## Release process inputs

Read only by the scripts a human runs to release.

| Variable | What it is |
| --- | --- |
| `TANDEM_NOTARY_PROFILE` | The notarytool keychain profile, `tandem` |
| `TANDEM_RELEASES_DIR` | Where every archive is kept, for deltas |
| `TANDEM_RELEASES_REPO` | The GitHub repo `just publish` uploads to |
| `TANDEM_UPDATE_KEY_FILE` | A private key file to sign the appcast with instead of the keychain's |
| `TANDEM_SPARKLE_DIR`, `TANDEM_DMG_TOOLS` | Tool folders for `sparkle.sh` and `make-dmg-macos.sh` |

## Dev tooling

Read by scripts, never by the app: `TANDEM_DEV_DIR`, `TANDEM_DEV_SHARED`, `TANDEM_DEV_FRESH` (`dev-env.sh`, `seed-dev-profile.sh`), `TANDEM_NO_SEED` (`seed-target.sh`), `TANDEM_DISK_FREE_GB` and `TANDEM_STALE_DAYS` (`clean-stale.sh`). `TANDEM_VAR` is only a placeholder in a `membench` error message. `TANDEM_MCP_TOOLS` appears only in ADR 0031, as the switch that was removed.

## Chromium switches

Set in code for every build, release included:

- `--use-mock-keychain`, in `tandem-engine-cef/src/runtime.rs`. Its comment says "until the app is signed", and the README says dev builds. In fact it is unconditional, so signed releases store Chromium's cookie key in the mock keychain too. See [not ready yet](#not-ready-yet).
- `--disable-features=MacAppCodeSignClone,UserMediaElement,UserMediaElementLegacy,GeolocationElement,WebAppInstallation`, in `switches.rs`.
- `--enable-features=BackForwardCacheSize:cache_size/2`, in `switches.rs`.
- `--load-extension` with the helper and installed extensions, only with `TANDEM_EXTENSIONS=1`.

Anything in `TANDEM_CHROMIUM_SWITCHES` is added on top.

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

- On: approvals, ad and tracker blocking, code mode, telemetry (if built with the key), Sparkle updates, the fixed Chromium switches above, mock keychain.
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
| `TANDEM_APPROVALS=off` | Agents send, delete and buy without asking. ADR 0037's guard is gone |
| `TANDEM_CHROMIUM_SWITCHES` | `--remote-debugging-port` gives any local process full DevTools control of every tab, past the broker |
| `TANDEM_UPLOAD_DIRS` | Widens the folders an agent may upload from |

The rest are harmless in a release. Prototype flags turn on code that was reviewed. Dev hooks write files or set timings. `TANDEM_TYPE_SCRIPT` opens pages in the human's window, and `TANDEM_PROBE_DIR` writes window pictures, so they are worth closing too.

Should they be reachable? Test runs need them, and every test run uses a temp profile and CEF cache. Nothing needs them on the human's everyday profile. ADR 0055 proposes honouring them only when both `TANDEM_PROFILE` and `TANDEM_CEF_CACHE` are set, and having `tandem-mcp` pass on only the variables marked for it.

## How a release is made

All of it runs on the release Mac by a human. CI builds and tests on Linux and macOS, and never builds a bundle, signs or publishes.

1. One time: Developer ID certificate, notarytool profile `tandem`, `just update-keys`, and the exports in `~/.zshrc` listed in [releasing](releasing.md#one-time-setup).
2. `just release <version>` runs `scripts/release/release-macos.sh`. It needs a clean tree and an untagged version. It calls `make-dmg-macos.sh` with `TANDEM_UPDATES=1`, `TANDEM_RELEASE_SIGN=1` and the official CEF, which calls `bundle-shell-macos.sh --release` then `sign-macos.sh`.
3. The disk image is signed, notarized with `notarytool --wait` and stapled, and the app is stapled.
4. The app is zipped into `TANDEM_RELEASES_DIR`. Sparkle's `generate_appcast` writes deltas from the last three releases and signs `appcast.xml` with the key in the login keychain.
5. The commit is tagged `v<version>`. Nothing leaves the Mac.
6. By hand: `git push origin v<version>`, then `just publish <version>`, which uploads to GitHub Releases in `TANDEM_RELEASES_REPO`, feed last.
7. Copies out there check `https://tandem-browser.com/appcast.xml` once a day. The site, on Vercel, redirects it to GitHub's latest release through `RELEASES_URL`.

`just release 0.0.0 --try` signs and notarizes without a tag, archive or feed. `--unsigned` signs ad hoc, for trying updates on this Mac.

### What is manual, and what could go wrong

- Telemetry. `TANDEM_TELEMETRY_KEY` is not among the exports in releasing, and `make-dmg-macos.sh` only warns when it is missing. A release made from a fresh shell ships with no usage or crash reports, and nothing stops it.
- The exports live in one person's `~/.zshrc`. A second release Mac, or a new shell, has to rebuild them from the doc.
- `RELEASES_URL` on Vercel is set by hand, and the releases repo does not exist yet. Until both are done, `/appcast.xml` answers 503 and release builds find nothing.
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
| Real keychain | Nothing | Releases use the mock keychain, so Chromium's cookie key is not in the login keychain. Moving a profile off it loses its cookies unless they are migrated. Decide before the first public release, since every later move needs a migration |

## Findings

1. No single list. This doc is the first. Every crate reads its own variable at its own point.
2. Values differ: `1` only for extensions, passkeys and background, `1`, `true` or `on` for recipes, tailors, panels and load ahead, `off` only for approvals, `off`, `0` or `false` for telemetry.
3. Three switches would let something outside the human turn off a safety feature on the human's own profile, through `tandem-mcp`. See [reachable in a release](#reachable-in-a-release).
4. The mock keychain ships in release builds, against its own comment and the README.
5. A release can ship without telemetry by mistake.
6. All seven ADRs behind the product flags are still "proposed", including approvals, which is on. Their status does not say whether the feature has shipped.
7. No feature has a way to be tried by a person outside a terminal. A colleague on the trial cannot turn on panels or load ahead.
