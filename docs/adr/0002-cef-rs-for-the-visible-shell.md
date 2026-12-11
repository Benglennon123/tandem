# 0002. cef-rs for the visible shell

- Status: accepted, "No sandbox for now" superseded by [0075](0075-chromiums-sandbox-is-on.md)
- Date: 2026-11-25

## Context

ADR 0001 puts the human's tabs in Chromium via CEF. We need a Rust binding, a way to get the CEF binaries, and an app layout macOS will run.

The default build must stay CEF free. CI and agents working on other crates should not download or link a 150 MB browser.

CEF on macOS has hard rules:

- The browser executable must load `Chromium Embedded Framework.framework` from `Contents/Frameworks` at runtime.
- Renderer, GPU and utility processes run from helper apps named `<App> Helper.app`, `<App> Helper (GPU).app`, `<App> Helper (Renderer).app`, `<App> Helper (Plugin).app` and `<App> Helper (Alerts).app`, also in `Contents/Frameworks`.
- `NSApp` must be an `NSApplication` subclass that implements `CefAppProtocol`, set up before anything else touches `NSApp`.
- `terminate:` must close browsers and leave the run loop, not call `exit()`.

## Decision

Use the `cef` crate from tauri-apps/cef-rs, pinned to `=156.7.0` (CEF 156.0.31, Chromium 156). It is the maintained binding, tracks CEF releases closely, and its bindings are generated per target.

- **Feature gate.** cef-rs is an optional dependency of `tandem-engine-cef` behind its `cef` feature. `tandem-shell` has a `cef` feature that turns it on. Nothing enables it by default, so `cargo build --workspace` never builds `cef-dll-sys`.
- **Binaries.** `cef-dll-sys`'s build script downloads the CEF "minimal" distribution from the Spotify CDN into `CEF_PATH/<cef version>/cef_<os>_<arch>`. The justfile sets `CEF_PATH` to `~/.local/share/cef` so every worktree shares one download. The build script also compiles `libcef_dll_wrapper` with cmake and ninja.
- **Default features off.** We take `cef` with `default-features = false`. That drops the macOS sandbox and the `bundle-cef-app` build utilities from our graph.
- **Our own bundler.** `scripts/release/bundle-shell-macos.sh` (run by `just bundle-shell` and `just shell`) builds with `--features cef`, then lays out `tandem-shell.app` with the framework and five helper apps. We do not use cef-rs's `bundle-cef-app`, because it runs `cargo build` without our feature flags.
- **Two executables.** `tandem-shell` is the browser process. `tandem-shell-helper` is copied into each helper app. It needs `required-features = ["cef"]` so default builds skip it.
- **Runtime in the engine crate.** `tandem_engine_cef::runtime` owns framework loading, the `NSApplication` subclass, `cef_initialize`, the message loop and shutdown. The app passes a callback that runs when CEF is ready.
- **Threading.** CEF runs its UI on the main thread. CEF objects are not `Send`, so they stay in a UI thread registry. `CefPage` holds a browser ID and posts tasks to the UI thread. Async callers wait on oneshot channels.
- **`unsafe`.** Allowed only in `tandem-engine-cef`, and only with the `cef` feature. The cef-rs wrapper macros and the objc2 class definition expand to `unsafe` code.
- **No sandbox for now.** Replaced by [0075](0075-chromiums-sandbox-is-on.md), which turns it on. `no_sandbox` was set, since enabling the sandbox needs the helper to start it before loading the framework.
- **Chrome runtime style, Views windows.** Each page is a CEF Views top level window with one browser view and no Chrome toolbar. tandem will draw its own chrome later.

## Consequences

Easier:

- Default builds, clippy and tests stay fast and CEF free, on Linux CI too.
- Bumping Chromium is a version bump of one crate. The CEF download follows the crate version.
- `CefEngine::open_page` and `CefPage::navigate` work for real, so the broker can drive visible tabs once it is wired in.

Harder:

- Building with CEF needs cmake and ninja, and about 150 MB of download on first build.
- The shell must run from its app bundle. `cargo run -p tandem-shell --features cef` fails because the framework is not next to the binary.
- We maintain the bundle layout and Info.plist ourselves.
- CEF keeps its own cookie store in its profile directory until `tandem-session` is wired into CEF's cookie manager. Until then, cookies do not flow between engines.
- No sandbox, no code signing and no notarization yet. Fine for development, not for shipping.
