# tandem

A highly performant shared browser for me and my agents.

## Problem

- **Agents browse blind.** They get hidden browsers I can't see, they can't get past logins without me, and I can't step in without breaking my flow. The browser built into T3 Code fixed a lot of this for me, but I want it closer to where I actually browse and work.
- **Browsers are heavy.** They eat memory. This one is built to be fast from day one, for developers to use every day. It's Mac only for now, since that's where most people who care about performance work today. If enough people ask, a Linux version is likely next.
- **Agent browsing is wasteful.** Dumping a full Wikipedia page into context is slow and burns tokens. Agents should use the browser the way we do.
- **No "AI browser".** No random AI features, nothing moving on its own, no tabs renamed for you. Light, calm and clean, built on strong primitives.

## Premise

- **Humans first.** Get the browser right for people. Everything an agent needs is built on top of that.
- **Fast and light.** A browser should be quick and lean for people. Agents just make that matter more.
- **Primitives over features.** Start with a few strong building blocks, not a pile of AI features no one asked for. Good primitives serve people and agents equally.

## Idea

One browser, shared by me and my agents.

- **Visible.** Every agent tab sits with my other tabs and work. I can click on it and see what it's doing at any point in time.
- **Shared sessions.** Agents share your sessions. Log in once and every agent reuses it.
- **Handoff.** An agent hits a CAPTCHA or 2FA, asks for me, I sort it, it carries on.
- **Takeover.** I click into an agent's tab and can see what's been done, what it's doing now and what its next task is. With one click I can pause it from here or from my agent chat.
- **Logged.** Every action recorded per agent.
- **MCP native.** Any agent drives it through MCP or code mode.

## How

- **Shell:** Rust, Chromium via CEF for the tabs I use.
- **Agent engine:** our own lightweight Rust engine. DOM, V8, network, accessibility tree. No pixels. Dozens of workers at once.
- **Broker:** Rust core that owns tabs, locks, handoffs and the log.
- **Escalation:** when the light engine breaks or needs a human, the task moves to a visible tab.

## Layout

- `crates/`: libraries. Core types, broker, engine trait, light engine, CEF engine, session store, MCP server, settings, history, import, passkeys and macOS chrome.
- `apps/`: binaries. `tandem-shell` (the app: browser, broker and MCP server), `tandem-mcp-stdio` (builds `tandem-mcp`, the command agents run), `tandemd` (headless daemon for dev and CI).
- `docs/`: [architecture](docs/architecture.md) and [decision records](docs/adr/).

## Dev

Setting up a new Mac: see [docs/setup.md](docs/setup.md).

Needs stable Rust and [just](https://github.com/casey/just). The `just` recipes for the workspace are plain `cargo` commands you can run by hand. The shell recipes are not: the justfile sets `CEF_PATH`, and `scripts/bundle-shell-macos.sh` stops with `set CEF_PATH` without it. To run the script directly, set it yourself:

```sh
CEF_PATH="$HOME/.local/share/cef-codecs" scripts/bundle-shell-macos.sh
```

```sh
just ci          # fmt check, clippy, tests
just run         # start tandemd on the default socket
just check-v8    # build the light engine with V8
```

### Connect an agent

The app and its MCP server are one thing. The bundle holds `tandem-mcp`, the command agent tools run. It starts the app if it is not open.

```sh
just connect claude-code      # or claude-desktop, cursor, codex, print
```

Without CEF, `just run` starts `tandemd` and `cargo run -p tandem-mcp-stdio -- --no-launch` reaches it.

### Browser chrome (macOS)

The sidebar, spaces, command bar and compact mode live in `crates/tandem-ui-mac`. `just shell` runs them with a Chromium browser in each tab. `just chrome` runs them without CEF, on placeholder pages.

```sh
just chrome                   # or: cargo run -p tandem-ui-mac --example chrome
just chrome --demo compact    # start in a given state: compact, peek, command, edit, space
just chrome --dark            # force dark mode (or --light)
```

| Keys | Action |
| --- | --- |
| Cmd+T | Command bar: new tab, or switch to a matching tab |
| Cmd+L | Command bar on the current URL |
| Cmd+W, Cmd+Shift+T | Close tab, reopen closed tab. Closing a pinned tab unloads it. |
| Cmd+1..9 | Go to tab |
| Ctrl+Tab, Ctrl+Shift+Tab | Last used tab. Hold Control and press Tab again to go further back. |
| Cmd+Opt+Down, Cmd+Opt+Up | Next or previous tab in sidebar order |
| Cmd+D, Cmd+Shift+D | Pin or unpin tab, duplicate tab |
| Right click, middle click a tab | Tab menu, close tab |
| Ctrl+1..9, two-finger swipe on the sidebar | Switch space |
| Cmd+B | Show or hide the sidebar (Cmd+S also works). Move the pointer to the left edge to peek the sidebar. |
| Cmd+[, Cmd+], Cmd+R | Back, forward, reload |


### Visible shell (CEF, macOS)

Default builds do not touch CEF. The shell needs the `cef` feature and an app bundle.

```sh
brew install cmake ninja      # cef-dll-sys builds its C++ wrapper with these
just shell                    # build, bundle, open the last session
just dmg                      # build a release app and package it as a disk image
just shell https://news.ycombinator.com
just check-cef                # clippy with CEF linked
```

`CEF_PATH` defaults to `~/.local/share/cef-codecs`, our CEF build with H.264 and AAC. Build it once with `just build-cef-codecs`. See [docs/cef-codecs.md](docs/cef-codecs.md). `CEF_PATH=$HOME/.local/share/cef` uses the official download instead, which cannot play H.264 or AAC. The bundle lands in `target/bundle/tandem-shell.app`. The CEF profile lives in `~/Library/Application Support/tandem/cef`. Set `TANDEM_CEF_CACHE` to use another one. Links that open a new window open a new tab instead. Dev builds use Chromium's mock keychain, so macOS does not ask for the keychain password on each rebuild. Close the window or press Cmd+Q to quit. See [ADR 0002](docs/adr/0002-cef-rs-for-the-visible-shell.md).

`just shell` is a dev build: its own profile, name and badged icon, so it runs beside the everyday app. `just dmg` packages a release app as a disk image for another Mac; see [docs/setup.md](docs/setup.md).

Before the first public release, work through the checklist in [docs/releasing.md](docs/releasing.md#before-the-first-public-release). Some choices there, such as the bundle id and the update key, can never change once a release ships.

## License

The code is under the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE). The tandem name, mark and icon are not. See [TRADEMARK.md](TRADEMARK.md) before you publish a fork, and [CONTRIBUTING.md](CONTRIBUTING.md) before you send a change. The bundled fonts are under the SIL Open Font License; their license files sit next to them in `site/src/fonts/`. CEF and Chromium keep their own BSD-style licenses.
