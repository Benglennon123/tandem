# Setup on a new Mac

How to get tandem building and running on another machine. tandem is Mac only.

## What you need

- macOS on Apple silicon or Intel.
- Xcode command line tools: `xcode-select --install`.
- [Homebrew](https://brew.sh).
- Rust through rustup. The repo pins the stable channel in `rust-toolchain.toml`, so rustup picks it up on its own.
- `just`, `cmake` and `ninja`. CEF needs the last two to build its wrapper.
- `python3`. The bundle script uses it. macOS ships one with the command line tools.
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

This builds and tests everything that does not need CEF. It needs no network beyond crates.io. The repo is private, so sign in with `gh auth login` first if git asks.

```sh
just ci
```

## Run the browser

```sh
just shell
```

The first run downloads CEF (about 135 MB) to `~/.local/share/cef` and builds its wrapper. The archive stays next to the unpacked copy, so CEF takes about 500 MB on disk. That takes a while. Later runs are incremental. Set `CEF_PATH` to put CEF elsewhere.

`just shell` builds `target/bundle/tandem-shell.app` and opens it on `https://example.com`. Pass a URL to start somewhere else: `just shell https://github.com`.

`just shell` runs in the foreground and holds the terminal until the app quits. Press Cmd+Q or close the window to quit.

On first launch macOS asks whether `tandem-shell` and `tandem-shell Helper (Alerts)` may send notifications. Allow both if you want site notifications. You can change this later in System Settings, Notifications.

To keep a copy outside the repo, build a release bundle and move it:

```sh
just bundle-shell --release
cp -R target/bundle/tandem-shell.app /Applications/
```

The bundle is unsigned. If macOS blocks it on first open, right click the app and choose Open.

## Connect an agent

```sh
just connect claude-code      # or claude-desktop, cursor, codex, print
```

This points the agent tool at `tandem-mcp` inside `target/bundle`. It builds the bundle only if it is missing, so it never replaces an app that is running. Run `just bundle-shell` yourself to pick up new changes.

The agent entry points into `target/`, so `cargo clean` breaks it until you bundle again. For daily use, copy the app to `/Applications` and run the copy's own setup instead:

```sh
/Applications/tandem-shell.app/Contents/MacOS/tandem-mcp setup claude-code
```

## Without CEF

`just chrome` opens the native chrome on placeholder pages. It is quick to build and good for UI work.

`just run` starts the headless daemon, `tandemd`. `cargo run -p tandem-mcp-stdio -- --no-launch` reaches it.

## Passkeys

Passkeys need a signed bundle with an entitlement Apple grants per team. See ADR 0011. Without it the bundle stays unsigned and passkeys stay off. The script needs all three variables below.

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
