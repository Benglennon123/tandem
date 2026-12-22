# Setup on a new Mac

How to get tandem building and running on another machine. tandem is Mac only.

## What you need

- macOS on Apple silicon or Intel.
- Xcode command line tools: `xcode-select --install`.
- [Homebrew](https://brew.sh).
- Rust through rustup. The repo pins an exact Rust version in `rust-toolchain.toml`, so rustup picks it up on its own. CI installs the same version. To move to a newer Rust, bump the version in `rust-toolchain.toml`, `.github/workflows/ci.yml` and `rust-version` in the root `Cargo.toml`, fix any new lints, then run `just ci`.
- `just`, `cmake` and `ninja`. CEF needs the last two to build its wrapper.
- `python3`. The bundle script uses it. macOS ships one with the command line tools.
- `cargo-about`, which lists the licenses of the Rust crates the app links. `just ci` and release bundles install it on first use, or install it once by hand: `cargo install cargo-about --locked --features cli`. See [licenses](licenses.md).
- Disk space: about 500 MB for CEF, about 5 GB for a debug build with `just ci`, and more if you also build release.

```sh
xcode-select --install
/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
brew install just cmake ninja
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Open a new terminal after installing rustup so `cargo` is on your path, or run `. "$HOME/.cargo/env"` in the current one.

`just` is required for the shell. The justfile sets `CEF_PATH`, which the bundle script needs.

## Get the code

```sh
git clone https://github.com/Benglennon123/tandem.git
cd tandem
```

## Check the workspace

This builds and tests everything that does not need CEF. It needs no network beyond crates.io.

```sh
just ci
```

## Run the browser

```sh
just shell
```

On a new Mac the justfile uses `~/.local/share/cef`, and the first run downloads the official CEF there (about 135 MB). That build cannot play H.264 or AAC, but runs everything else, the benchmarks included. This is the path to take if you are trying tandem.

Releases use our CEF build with H.264 and AAC, from `~/.local/share/cef-codecs`. When that folder exists, the justfile uses it instead. Building it with `just build-cef-codecs` is optional and takes about 3 hours and 150 GB of free disk. Its default work dir is an APFS image on the maintainer's external disk, so pass `--work DIR` on any other Mac. See [cef-codecs.md](cef-codecs.md). The first run also builds CEF's wrapper. Later runs are incremental.

`just shell` builds `target/bundle/tandem-shell.app` and opens it on the last session. A fresh profile starts on the welcome. Pass a URL to open it in a new tab: `just shell https://github.com`.

`just shell` is a dev build. It gets its own profile, the name `tandem · <branch>`, and a badged icon, so it runs beside your everyday tandem without sharing cookies or a Dock slot. Its first run copies cookies and site storage from your everyday tandem, if you have one, so a new worktree starts signed in where you are. Agents that drive the dev build can then reach those accounts. `TANDEM_DEV_FRESH=1` starts it signed out. `TANDEM_DEV_SHARED=1 just shell` uses your everyday profile instead, and then keeps the everyday name and icon.

`just shell` runs in the foreground and holds the terminal until the app quits. Press Cmd+Q or close the window to quit.

On first launch macOS asks whether `tandem` and `tandem-shell Helper (Alerts)` may send notifications. Allow both if you want site notifications. You can change this later in System Settings, Notifications.

## Install a copy

```sh
just dmg
```

This builds a release app and writes `target/bundle/tandem-<version>-<commit>.dmg`. Open the image, drag tandem onto Applications, and eject. It sits beside any dev build.

`TANDEM_VERSION=1.2.3 just dmg` stamps a version into Info.plist and the image name. The default is 0.0.0, and the commit is always part of the file name.

Set `TANDEM_TELEMETRY_KEY` to the PostHog project key for a release that sends usage and crash reports. Only the maintainer has the key. Without it the app sends nothing, so your own builds send nothing. See [telemetry](telemetry.md).

The app has an ad hoc signature, not a Developer ID. On a Mac that downloaded the image, the first open is blocked: open System Settings, Privacy & Security, and choose Open Anyway. A copy carried over on a disk or by `scp` opens normally.

The first run installs a pinned `dmgbuild` into `~/Library/Caches/tandem`, so it needs the network and `python3`. The app is bundled into `target/bundle/dmg-app`, so a dev build running from `target/bundle` is left alone.

`just dmg --debug` packages a debug build, to check the packaging without waiting for a release build.

A build that updates itself, signed and notarized, comes from `just release`. It needs the maintainer's Apple account and keychain. The steps are in `releasing.md` in the private tandem-notes repo.

The main app's Info.plist carries a usage string for each device a site can ask for: Bluetooth, camera, microphone, audio capture, location, local network and passkeys. macOS kills an app that reaches one of these without its string. The template is `apps/tandem-shell/bundle/Info.plist`, with the signing entitlements beside it. A new device permission needs a key there and in the `REQUIRED` list in `apps/tandem-shell/tests/bundle_plist.rs`, which fails `cargo test` when a key or its copy is missing. Check the built app with `/usr/libexec/PlistBuddy -c Print target/bundle/dmg-app/tandem-shell.app/Contents/Info.plist`.

## Connect an agent

In the app, press Cmd+Shift+A, then "Connect an agent". From a terminal, for a dev build:

```sh
just connect claude-code      # or claude-desktop, cursor, codex, print
```

This points the agent tool at `tandem-mcp` inside `target/bundle`. It builds the bundle only if it is missing, so it never replaces an app that is running. Run `just bundle-shell` yourself to pick up new changes.

The agent entry points into `target/`, so `cargo clean` breaks it until you bundle again. For daily use, install the DMG and connect from inside the app, or run the installed copy's own setup:

```sh
/Applications/tandem.app/Contents/MacOS/tandem-mcp setup claude-code
```

## Optional: many worktrees at once

`just setup` is for working in many git worktrees side by side, as the maintainer does. It turns on the repo's git hooks, so a new worktree starts from another checkout's build, and installs a background job that frees the `target/` of stale worktrees when disk runs low. You don't need it for one checkout. Build recipes reuse another checkout's build only when one exists, so with a single clone they compile from scratch.

## Without CEF

`just chrome` opens the native chrome on placeholder pages. It is quick to build and good for UI work.

## Passkeys

Passkeys on a phone, by QR code, and on a USB security key need no signing.

Touch ID passkeys need a bundle signed with a Developer ID and a provisioning profile that allows the keychain access group `<team>.<bundle ID>.webauthn`, as Developer ID profiles do. `scripts/release/sign-macos.sh` adds the group. An unsigned dev build has no Touch ID passkeys, and works otherwise.

Passkeys in iCloud Keychain, through `tandem-passkeys`, also need an entitlement Apple grants per team. It is pending for the maintainer's. With it on, Touch ID passkeys saved before can't be reached. See the passkey flow in [pages](architecture/pages.md#passkey-flow). The script needs all three variables below.

```sh
TANDEM_PASSKEYS_ENTITLED=1 \
  TANDEM_SIGN_IDENTITY="Developer ID Application: ..." \
  TANDEM_PROVISIONING_PROFILE=path/to/profile.provisionprofile \
  just bundle-shell
```

## Where your data lives

- Settings and app data: `~/.local/share/tandem/`. `TANDEM_PROFILE` overrides it.
- Chromium's profile, with cookies and site data: `~/Library/Application Support/tandem/cef/`. `TANDEM_CEF_CACHE` overrides it.
- Nothing syncs between machines. Copy both folders to move a profile, with tandem closed on both.

## Troubleshooting

- `no CEF framework under ...`: the CEF download did not finish. Delete `~/.local/share/cef` and run `just shell` again.
- `cmake` or `ninja` not found: `brew install cmake ninja`.
- Build fails after pulling: `cargo clean -p tandem-shell` and rebuild.
- Agent cannot find `tandem-mcp` after `cargo clean`: run `just bundle-shell`, or point the agent at the `/Applications` copy.
