# Architecture

tandem is one browser shared by a human and their agents. Every tab runs in Chromium through CEF, patched where CEF falls short. One exception, behind a flag: streaming sites in WebKit. A native AppKit window sits around the pages. One broker owns every agent's tab and checks every action. Agents reach it over MCP on a local socket, never the network.

This page is the map. Each part links to an explainer with the detail.

## The big picture

```mermaid
flowchart TB
    Human(("Human"))
    Agent(("Agent<br/>Claude Code, Codex,<br/>any MCP client"))
    Bridge["tandem-mcp<br/>stdio bridge"]

    subgraph shell["tandem-shell, one app"]
        Chrome["Chrome<br/>AppKit window"]
        MCP["MCP server<br/>execute, screenshot"]
        V8["Code mode<br/>V8 isolate per run"]
        Broker["Broker<br/>tabs, control, approvals"]
        Engine["Engine<br/>tandem-engine-cef"]
    end

    Chromium[("Chromium through CEF<br/>every tab, patched")]

    Agent -- "MCP on stdio" --> Bridge
    Bridge -- "Unix socket" --> MCP
    MCP --> V8
    V8 -- "tandem.* calls" --> Broker
    Broker -- "Page::act, Page::snapshot" --> Engine
    Human --> Chrome
    Chrome -- "takeover, hand back" --> Broker
    Chrome --> Engine
    Engine --> Chromium
```

- The human's clicks go from the chrome straight to the engine. Agents' calls always pass the broker first.
- One connection is one agent. Three Claude Code sessions get three sets of tabs.
- The human and agents share one engine and one profile, so a site that works for the human works for the agent, signed in.

## Processes

```mermaid
flowchart LR
    subgraph app["tandem-shell process"]
        M["Main thread<br/>chrome and CEF browser process"]
        T["Thread tandem-mcp<br/>tokio, broker, MCP socket"]
    end
    R["Renderers<br/>one per site"]
    G["GPU process"]
    N["Network service"]
    B["tandem-mcp<br/>one per agent"]
    B -- "socket" --> T
    M --- R
    M --- G
    M --- N
```

The app's main thread runs AppKit and Chromium's browser process together. The broker and MCP server run on one background thread. Chromium starts its own helpers as Chrome does.

## Crates

`tandem-core` holds the shared plain data and sits under everything.

| Layer | Crates |
| --- | --- |
| Agent path | `tandem-mcp` the tools, `tandem-codemode` the V8 sandbox, `tandem-v8` the one V8 platform, `tandem-broker` tab state and policy, `tandem-recipes` replayed scripts, `tandem-connect` agent apps' configs |
| Engine | `tandem-engine` the traits, `tandem-engine-cef` Chromium through CEF, `tandem-adblock` ad and tracker rules, `tandem-webkit` pages for streaming sites, which no agent drives |
| Chrome | `tandem-ui-mac`, with `model` as plain data and `mac` as AppKit, `tandem-passkeys`, `tandem-access` macOS permissions |
| Profile | `tandem-session` site permissions, `tandem-settings`, `tandem-history`, `tandem-site-rules`, `tandem-tailors`, `tandem-extensions`, `tandem-favicons`, `tandem-picture-book`, `tandem-import`, `tandem-durable` crash-safe writes, `tandem-account` |
| Measuring | `tandem-telemetry`, `tandem-memory`, `tandem-energy`, `tandem-responsiveness` |
| Apps | `apps/tandem-shell` the browser, `apps/tandem-mcp-stdio` the bridge and `setup`, `apps/tandem-memstat` the benchmarks, `bench/runner` the agent benchmark |

What each crate owns is in [`AGENTS.md`](../AGENTS.md#layout).

## Dependency rules

- The engine depends on `tandem-engine`, `tandem-core` and `tandem-session`. Never on the broker, and never on `tandem-adblock`: the app sets its `filter::RequestFilter`.
- The broker depends on the engine traits, never on a concrete engine.
- Only apps wire the concrete engine into the broker. Broker and MCP tests use a recording engine of their own that loads nothing, so they test the rules, not pages.
- `tandem-mcp` depends on the broker. It holds no tab state of its own.

### The second engine

Chromium cannot play protected media in tandem, and WebKit can. So a short list of streaming sites, only Spotify for now, opens in WebKit on macOS 14 and later, unless `TANDEM_STREAMING_IN_WEBKIT` is off. The human and agents share one engine everywhere else, and that stays the rule.

`tandem-webkit` does not implement the engine traits, because those are for agents. The app picks the engine per tab, in `apps/tandem-shell/src/chrome/webkit_tabs.rs`. Every feature a tab has must be built again there or left out, so keep the list of sites short. See "DRM" in [media](media.md).

## The parts

### How agents drive tandem

An agent sends one JavaScript program to `execute`, a whole task in one call. It runs in a fresh V8 isolate with limits on time and memory, and reaches the browser only through the `tandem` API. Each call goes to the broker as that agent. Pages read back as a compact outline from Chromium's accessibility tree, and an action returns only what changed.

Read more: [how agents drive tandem](architecture/agents.md). Connecting, code mode, page JavaScript, approvals, recipes, actions and snapshots.

### Who controls a tab

Each agent tab is in one state: the agent drives, it waits on the human, it waits for an approval, or the human has it. The human takes over by clicking in, and hands back from the pill. Anything that sends, posts, deletes or pays waits for the human's answer.

```mermaid
stateDiagram-v2
    direction LR
    Agent --> AwaitingHuman: requestHuman
    Agent --> AwaitingApproval: cannot be undone
    AwaitingApproval --> Agent: answered
    Agent --> Human: human clicks in
    AwaitingHuman --> Human: human acts
    Human --> Agent: hand back
```

Read more: [who controls a tab](architecture/control.md). Handoff, takeover, taking the human's tabs, and the agents page.

### How tandem reaches into Chromium

Stock CEF has no preconnect, no prerendering, no screen picker and no proprietary codecs. tandem adds what it needs in five layers, lightest first: switches at launch, handlers in the browser process, its own code and messages in each renderer, in-process DevTools for agent tabs, and seven small patches to CEF and Chromium.

Read more: [how tandem reaches into Chromium](architecture/chromium.md). Every renderer message and patch, and what each makes possible.

### Pages before you ask

tandem reads intent early and starts the work before the click. It warms connections and loads ahead from the command bar, prefetches and prerenders links under a resting pointer, reloads sidebar rows on hover, and shows a tab's last frame while it loads. Most link clicks show within 50 ms.

Read more: [pages before you ask](architecture/speed.md). The guard rails, the numbers, and how they are measured.

### The chrome

The window, sidebar, command bar, split view, settings and welcome are native AppKit. Their logic is plain data with tests in `tandem-ui-mac/src/model/`. Tabs off screen for 10 minutes unload and come back where they were.

Read more: [the chrome](architecture/chrome.md).

### Pages and what they ask for

Popups, permission prompts, dialogs, failed loads, downloads, passkeys, ad blocking, extensions and tailors. A dialog in an agent's tab pauses the agent until the human answers. A permission prompt leaves the tab with the agent and tells it in the action's note. Only the human can allow it.

Read more: [pages and what they ask for](architecture/pages.md).

### Your data

History, settings, the session and site rules live in the profile on the Mac. Every file is written so that a crash, a forced quit or a power cut never loses it. Chromium keeps cookies and storage. Agent tabs share the human's logins.

Read more: [your data](architecture/data.md). The profile, session restore, history, what is never lost, and quitting.

## Elsewhere

- [Performance](performance.md): how speed, memory and energy are measured, and the findings.
- [Telemetry](telemetry.md): every event tandem sends.
- [Flags](flags.md): every `TANDEM_*` variable.
- [CEF with H.264 and AAC](cef-codecs.md): building CEF with tandem's patches.
- [Brand](brand.md): how the chrome looks, reads and moves.
