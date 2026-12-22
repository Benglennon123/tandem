<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/mark-dark.svg">
  <img src="docs/readme/mark-light.svg" alt="The tandem mark: a solid circle and an open ring, overlapping" width="96">
</picture>

# tandem

**A Mac browser for you and your agents. Fast, light, and shared in plain view.**

Your coding agent works in its own tab beside yours, with your logins. You see every step, it asks before anything it can't undo, and you can take over in one click.

<img src="docs/readme/demo.gif" alt="Claude Code in a terminal is asked to check sign-up on localhost. In tandem below, Claude opens its own tab while the human keeps reviewing a pull request, then the human clicks Claude's tab, allows each Create account click, and Claude reports back in the terminal." width="100%">

[Download the alpha](https://tandem-browser.com/download) · [For agents](#for-agents) · [Website](https://tandem-browser.com) · [Architecture](docs/architecture.md) · [Contributing](CONTRIBUTING.md)

If tandem is useful to you, a star helps other people find it.

![macOS](https://img.shields.io/badge/macOS-13%2B-22201C?style=flat-square&labelColor=F4F1EA&logo=apple&logoColor=22201C)
![Chromium](https://img.shields.io/badge/engine-Chromium-22201C?style=flat-square&labelColor=F4F1EA)
![MCP](https://img.shields.io/badge/agents-MCP-3A5BB8?style=flat-square&labelColor=F4F1EA)
[![License](https://img.shields.io/badge/license-Apache%202.0-22201C?style=flat-square&labelColor=F4F1EA)](LICENSE)

</div>

tandem is an early alpha for macOS 13 or later on Apple silicon. It is free and open source under Apache 2.0. [Download it](https://tandem-browser.com/download) from [tandem-browser.com](https://tandem-browser.com). Some things will break, so please [tell us what does](https://github.com/Benglennon123/tandem/issues). It keeps itself up to date. To point an agent at it, see [for agents](#for-agents). Plain facts, known gaps and comparisons are at [tandem-browser.com/facts](https://tandem-browser.com/facts).

This is the tandem at tandem-browser.com. It is not [hydro13/tandem-browser](https://github.com/hydro13/tandem-browser), a different project with the same name.

<br>

## Why

- **The web should feel instant.** Pages render before I click, and we keep shaving time off every step. Mac only for now. Linux if enough people ask.
- **Browsers are heavy.** tandem aims to use less memory than Chrome, Zen and the rest.
- **Agents should work with me.** In tabs beside mine, with my logins, in plain view.
- **Agents should be cheap.** We measure every change to cut what a task costs.
- **No "AI browser".** No random AI features, nothing moving on its own, no tabs renamed for you. Light, calm and clean, built on strong primitives.

## What I believe

| | |
| --- | --- |
| **Humans first** | Get the browser right for people. Everything an agent needs is built on top of that. |
| **Fast and light** | A browser should be quick and lean for people. Agents just make that matter more. |
| **Primitives over features** | A few strong building blocks, not a pile of AI features no one asked for. Good primitives serve people and agents equally. |

## One browser, shared

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="site/src/assets/screens/agent-panel-dark.png">
  <img align="right" width="340" src="site/src/assets/screens/agent-panel-light.png" alt="The agent panel: Claude is working in this tab, with a Take over button.">
</picture>

- **Visible.** Every agent tab sits with my other tabs. I can click on it and see what it's doing at any moment.
- **Shared sessions.** Agents reuse my logins. Log in once and every agent is signed in.
- **Handoff.** An agent hits a CAPTCHA or 2FA, asks for me, I sort it, it carries on.
- **Takeover.** I click into an agent's tab and see what it has done, what it's doing now and what's next. One click pauses it, from the tab or from my agent chat.
- **Logged.** Every click, type and navigation is recorded per agent.
- **Private stays private.** Agents never see private windows.

## A good browser first

Native AppKit around Chromium. It feels like a Mac app, and the sites I use behave as I expect.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="site/src/assets/screens/command-dark.png">
  <img src="site/src/assets/screens/command-light.png" alt="The command bar. Typing github.com offers to switch to the GitHub tab that is already open." width="100%">
</picture>

- **A command bar for everything.** Tabs, history and search in one place. Type a site that's already open and it takes you there.
- **Spaces with their own logins.** Keep work and home apart. Swipe between them, or press Control and a number.
- **Tabs that tidy themselves.** Tabs you haven't looked at in a while unload, and wake when you come back.
- **Essentials and pinned tabs.** Your favourite sites, kept open, right where you left them.
- **Glance.** Shift-click a link to preview it over the page. Keep it, or press Escape.
- **Ad and tracker blocking built in.** EasyList and EasyPrivacy, compiled into the app.
- **Brings your stuff.** Imports tabs, bookmarks and history from Safari, Chrome, Arc and more.

<details>
<summary><b>Keyboard shortcuts</b></summary>
<br>

| Keys | Action |
| --- | --- |
| <kbd>⌘</kbd> <kbd>T</kbd> | Command bar: new tab, or switch to a matching tab |
| <kbd>⌘</kbd> <kbd>L</kbd> | Command bar on the current URL |
| <kbd>⌘</kbd> <kbd>W</kbd> · <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>T</kbd> | Close tab, reopen closed tab. Closing a pinned tab unloads it. |
| <kbd>⌘</kbd> <kbd>1</kbd>…<kbd>9</kbd> | Go to tab |
| <kbd>⌃</kbd> <kbd>Tab</kbd> · <kbd>⌃</kbd> <kbd>⇧</kbd> <kbd>Tab</kbd> | Last used tab. Hold Control and press Tab again to go further back. |
| <kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>↓</kbd> · <kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>↑</kbd> | Next or previous tab in sidebar order |
| <kbd>⌘</kbd> <kbd>D</kbd> · <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>D</kbd> | Pin or unpin tab, duplicate tab |
| Right click · middle click a tab | Tab menu, close tab |
| <kbd>⌃</kbd> <kbd>1</kbd>…<kbd>9</kbd> · two-finger swipe on the sidebar | Switch space |
| <kbd>⌘</kbd> <kbd>B</kbd> | Show or hide the sidebar. Move the pointer to the left edge to peek. |
| <kbd>⌘</kbd> <kbd>[</kbd> · <kbd>⌘</kbd> <kbd>]</kbd> · <kbd>⌘</kbd> <kbd>R</kbd> | Back, forward, reload |

</details>

## Get started

**1. Install.** [Download the alpha](https://tandem-browser.com/download) and drag it to Applications. It needs macOS 13 or later on Apple silicon. To build it yourself, see [build from source](#build-from-source).

**2. Connect an agent.** tandem speaks MCP. In tandem, press <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>A</kbd> and connect Claude Code, Claude Desktop, Cursor or Codex with one click. Or use the terminal, where `print` gives you a config for anything else.

```sh
/Applications/tandem.app/Contents/MacOS/tandem-mcp setup claude-code   # or claude-desktop, cursor, codex, print
```

The agent starts tandem if it isn't open. That's it.

**3. Ask your agent to browse.** It opens its own tab next to yours and gets to work.

## For agents

Agents don't get fifty tools to call one at a time. They get one, `execute`, and write a short script against a small `tandem` API. It runs in a sandboxed V8 isolate, so a whole task can happen in one call.

```js
const tab = tandem.openTab();
tandem.navigate(tab, "https://news.ycombinator.com");
const { text } = tandem.snapshot({ query: "comments" });
return text;
```

- **Reads pages, not pixels.** A compact accessibility outline, with refs to act on, instead of screenshots.
- **Acts like a person.** `click`, `typeText`, `fillForm`, `selectOption`, `uploadFile`, `waitFor` and the rest, in real Chromium.
- **Asks for help.** `requestHuman` puts a "needs you" on the tab and waits until I've sorted it.
- **Follows my rules.** Site rules I write tell every agent how to behave on a site.
- **Many at once.** Three Claude Code sessions and a Codex, each in its own tabs. No profile locks.

The full API is in [`crates/tandem-mcp/src/code/api.d.ts`](crates/tandem-mcp/src/code/api.d.ts).

## How it's built

```
┌─────────────────────────── tandem.app ───────────────────────────┐
│                                                                  │
│   macOS chrome (AppKit)        MCP server  ◀── agents, over a    │
│   sidebar, spaces, command bar     │           local socket      │
│            │                       │                             │
│            └──────────▶  broker  ◀─┘                             │
│                     tabs, locks, handoffs, the log               │
│                            │                                     │
│                   Chromium via CEF                               │
│            one engine for every tab, mine and theirs             │
└──────────────────────────────────────────────────────────────────┘
```

- **Shell:** Rust, with native AppKit chrome.
- **Engine:** Chromium through CEF runs every tab, mine and the agents'. One engine, so a site that works for me works for them.
- **Broker:** a Rust core that owns tabs, locks, handoffs and the log.
- **Agents:** MCP, with a code mode that runs agent-written JavaScript in a sandboxed V8 isolate.

Everything stays on my Mac. Agents connect over a local socket, not the network. Read more in [architecture](docs/architecture.md).

<details>
<summary><b>Repo layout</b></summary>
<br>

| Path | What lives there |
| --- | --- |
| [`apps/tandem-shell`](apps/tandem-shell) | The app: browser, broker and MCP server |
| [`apps/tandem-mcp-stdio`](apps/tandem-mcp-stdio) | `tandem-mcp`, the command agents run, and client setup |
| [`crates/tandem-ui-mac`](crates/tandem-ui-mac) | Native macOS chrome: sidebar, spaces, command bar |
| [`crates/tandem-engine-cef`](crates/tandem-engine-cef) | The Chromium engine, for my tabs and the agents' |
| [`crates/tandem-broker`](crates/tandem-broker) | All tab state and policy |
| [`crates/tandem-mcp`](crates/tandem-mcp) | MCP tools and the code mode API |
| [`crates/`](crates) | The rest: core types, sessions, history, import, ad blocking, passkeys, settings and more |
| [`bench/`](bench) | The agent benchmark and site compatibility suite |
| [`site/`](site) | [tandem-browser.com](https://tandem-browser.com), in Astro |
| [`docs/`](docs) | Architecture, brand and guides |

The full map is in [AGENTS.md](AGENTS.md#layout).

</details>

## Build from source

You need a Mac, stable Rust and [just](https://github.com/casey/just). A new Mac is covered in [docs/setup.md](docs/setup.md).

```sh
brew install just cmake ninja # cef-dll-sys builds its C++ wrapper with cmake and ninja
just shell                    # build, bundle and open the dev app
just connect claude-code      # point an agent at it
```

The first `just shell` downloads the official CEF (about 135 MB). It runs everything except H.264 and AAC video, so some video sites won't play. Releases use our own CEF build with those codecs. Building it is optional and takes hours and about 150 GB of disk: see [docs/cef-codecs.md](docs/cef-codecs.md).

`just shell` is a dev build with its own profile, name and badged icon, so it runs beside the everyday app. Each checkout gets its own profile and socket.

<details>
<summary><b>More commands</b></summary>
<br>

```sh
just ci                        # fmt check, clippy and tests on what your branch touches
just check-cef                 # clippy with CEF linked
just check-v8                  # code mode with V8
just shell https://example.com # open on a URL
just dmg                       # release app, packaged as a disk image
just chrome                    # the chrome alone, on placeholder pages, no CEF
just chrome --demo compact     # start in a state: compact, peek, command, edit, space
just chrome --dark             # force dark mode, or --light
```

</details>

<details>
<summary><b>About CEF_PATH</b></summary>
<br>

The workspace recipes are plain `cargo` commands you can run by hand. The shell recipes are not: the justfile sets `CEF_PATH`, and `scripts/release/bundle-shell-macos.sh` stops without it.

```sh
CEF_PATH="$HOME/.local/share/cef-codecs" scripts/release/bundle-shell-macos.sh
```

`CEF_PATH` defaults to `~/.local/share/cef-codecs`, our CEF build with H.264 and AAC. See [docs/cef-codecs.md](docs/cef-codecs.md). `CEF_PATH=$HOME/.local/share/cef` uses the official download instead, which can't play H.264 or AAC. The bundle lands in `target/bundle/tandem-shell.app`. The CEF profile lives in `~/Library/Application Support/tandem/cef`, or wherever `TANDEM_CEF_CACHE` points. Dev builds use Chromium's mock keychain, so macOS doesn't ask for the keychain password on each rebuild. See [docs/flags.md](docs/flags.md#not-ready-yet).

</details>

## Privacy

My browsing stays on my Mac. History, cookies and settings live in my profile, and passwords stay in the macOS Passwords app. tandem sends anonymous usage and crash reports by default, never with URLs, titles or anything typed. The first welcome step shows both switches, so you can turn them off before anything is sent. `DO_NOT_TRACK=1` works too. Every event is listed in [docs/telemetry.md](docs/telemetry.md).

## Contributing

tandem is built by one person, in spare time, for fun. Bug reports are the most useful thing you can send. For anything bigger than a small fix, open an issue first. Read [CONTRIBUTING.md](CONTRIBUTING.md) before you send a change, and report security problems privately as [SECURITY.md](SECURITY.md) says.

## Thanks

The card that comes up when you rest on a tab, with its quick actions, is inspired by [Ardia](https://github.com/ardia-browser/ardia). Dragging a tab to the side of the page to split it takes after Ardia and [Zen](https://github.com/zen-browser/desktop).

## License

The code is under the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE). The tandem name, mark and icon are not. See [TRADEMARK.md](TRADEMARK.md) before you publish a fork.

The app ships Chromium, V8, Rust crates, EasyList and EasyPrivacy, Geist and Geist Mono, and Sparkle under their own licenses, listed in NOTICE and shown in Settings, Updates. The website's fonts are under the SIL Open Font License, with their license files in `site/src/fonts/`. See [docs/licenses.md](docs/licenses.md).

<br>

<div align="center">
<sub>Made on a Mac, for people who browse with agents.</sub>
</div>
