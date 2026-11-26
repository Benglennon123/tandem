# Setup on a new Mac

How to get tandem building and running on another machine. tandem is Mac only.

## What you need

- macOS on Apple silicon or Intel.
- Xcode command line tools: `xcode-select --install`.
- [Homebrew](https://brew.sh).
- Rust through rustup. The repo pins the stable channel in `rust-toolchain.toml`, so rustup picks it up on its own.
- `just`, `cmake` and `ninja`. CEF needs the last two to build its wrapper.
- `python3`. The bundle script uses it. macOS ships one with the command line tools.
- About 2 GB of disk for CEF and around 10 GB for the build.

```sh
xcode-select --install
/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
brew install just cmake ninja
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Open a new terminal after installing rustup so `cargo` is on your path.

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

The first run downloads CEF (around 500 MB) to `~/.local/share/cef` and builds it. That takes a while. Later runs are incremental. Set `CEF_PATH` to put CEF elsewhere.

`just shell` builds `target/bundle/tandem-shell.app` and opens it on `https://example.com`. Pass a URL to start somewhere else: `just shell https://github.com`.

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

This points the agent tool at `tandem-mcp` inside `target/bundle`. If you copied the app to `/Applications`, run the copy's own setup instead:

```sh
/Applications/tandem-shell.app/Contents/MacOS/tandem-mcp setup claude-code
```

## Without CEF

`just chrome` opens the native chrome on placeholder pages. It is quick to build and good for UI work.

`just run` starts the headless daemon, `tandemd`. `cargo run -p tandem-mcp-stdio -- --no-launch` reaches it.

## Passkeys

Passkeys need a signed bundle with an entitlement Apple grants per team. See ADR 0011. Without it the bundle stays unsigned and passkeys stay off.

```sh
TANDEM_PASSKEYS_ENTITLED=1 TANDEM_SIGN_IDENTITY="Developer ID Application: ..." just bundle-shell
```

## Where your data lives

- Settings and app data: `~/.local/share/tandem/`. `TANDEM_PROFILE` overrides it.
- Chromium's profile, with cookies and site data: `~/Library/Application Support/tandem/cef/`. `TANDEM_CEF_CACHE` overrides it.
- Nothing syncs between machines. Copy both folders to move a profile, with tandem closed on both.

## Troubleshooting

- `no CEF framework under ...`: the CEF download did not finish. Delete `~/.local/share/cef` and run `just shell` again.
- `cmake` or `ninja` not found: `brew install cmake ninja`.
- Build fails after pulling: `cargo clean -p tandem-shell` and rebuild.
