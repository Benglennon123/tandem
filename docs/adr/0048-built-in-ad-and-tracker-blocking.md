# 0048. Built-in ad and tracker blocking with adblock-rust

- Status: proposed
- Date: 2026-12-02

## Context

Ad and tracker blocking is gap 3 in [the market notes](../market.md#gaps-ranked-for-developers). Most developers run uBlock everywhere. Ads also cost agents: ad frames and slots fill snapshots and cover the controls an agent wants to click.

The options:

- **Zen's blocker.** Zen is Firefox and uses Firefox add-ons. Nothing of it ports to Chromium.
- **uBlock Origin Lite as an extension.** Extensions already run in our tabs, but installing them, their buttons and the `tabs` API are still to build (ADR 0043). uBlock Origin itself is Manifest V2, which Chromium 156 no longer runs. Lite is fully declarative: no custom filters, and cosmetic filtering only after the human grants each site.
- **Built in.** Brave's `adblock-rust` (crate `adblock`, MPL-2.0) is the engine inside Brave. It reads EasyList syntax, answers "block this request?" and "which selectors to hide on this page?", and serializes a compiled engine to bytes. Brave moved it to FlatBuffers in 2025, which cut its memory by about 75% ([Brave](https://brave.com/privacy-updates/36-adblock-memory-reduction/)). Firefox's source tree carries it too.

The human chose built in, so blocking ships without waiting for extensions.

CEF gives us the hooks. Each tab's `RequestHandler` (`embed/request.rs`) can return a `ResourceRequestHandler` for any request, and its `on_before_resource_load` can cancel it. Today only license requests get one (`embed/license_watch.rs`). The render process handler (`notify.rs`) already runs code in each new page for passkeys.

## Decision

Block ads and trackers in tandem itself, with `adblock-rust`, EasyList and EasyPrivacy.

### Where the code lives

- **`crates/tandem-adblock`**, new. Owns the lists, the compiled engine, and the plain rules: whether a request is blocked, and which selectors a page hides. No CEF. Unit tests run on small filter sets, with no network.
- **`tandem-engine-cef`** gains a hook, not the crate: a `RequestFilter` trait the app sets once at start. The engine asks it about each request and each new page. The engine stays free of `adblock`, as it is free of the broker.
- **`apps/tandem-shell`** wires them together. Its filter reads the global switch from settings and the site's override from `tandem-session`, then asks `tandem-adblock`.

### The lists

- EasyList and EasyPrivacy are checked in gzipped under `crates/tandem-adblock/lists/`, with their source URL and date at the top. Gzipped, they are 1.2 MB and stay out of diffs, rather than 140,000 lines. `just adblock-lists` fetches them again by hand.
- A `build.rs` compiles them into a serialized engine, and the app embeds the bytes. Launch only deserializes them. Brave's numbers put that near 20 ms for a list of this size.
- The engine loads on a background thread after the first window shows. A request made before it is ready goes through. Loading logs `what=adblock` with its time and size.
- We take the lists under CC BY-SA 3.0, one of their two licenses. The About window and `docs/` credit them.
- Updating the lists in the background comes later, in its own record.
- Future work: each refresh adds about 1.2 MB to the repository's history. Browsers usually fetch lists at run time, or fetch a pinned, hashed copy when a release is built, and keep none in the repository. When background updates land, the checked-in lists become only a first-launch fallback. Then decide whether to fetch a pinned copy at release time and take them out of the repository.

### What is blocked

- **Requests.** Every subresource of a page is checked against the engine with its URL, its type and the URL of the tab's top page. A match is cancelled. A top-level navigation is never blocked. This covers the human's tabs, agent tabs, popups and agent popups. Requests with no tab, such as a service worker's, come later through the request context's own handler.
- **Hidden elements.** Each page gets the hiding rules written for its site, plus the generic ones its own exceptions do not turn off, as a stylesheet added when the page's document starts. Generic rules that hide by class or id, which need the page's classes, come in a second step.
- **tandem's own exceptions.** `lists/tandem.txt` is compiled after the two lists and lets through what sites need and the lists block. Since 2026-12-05 it allows bot protection checks, DataDome and HUMAN, whose blocking made sites such as NYT and Forbes show tandem a block page. See `docs/site-compat.md`.
- **Scriptlets** (`##+js(…)`) are left out for now. Their usual source is uBlock Origin's resources, which are GPL-3.0. Choosing a source is its own decision.

As built, the stylesheet is added from the browser side: each frame's load handler, when its document starts, runs a short script that adopts it (`document.adoptedStyleSheets`). It adds no element, so the page's DOM and an agent's snapshot stay as they were, apart from what it hides. It can come a moment after the page's first scripts, so an ad may show briefly. Moving it into the render process handler, as the passkey shim is, would close that gap if it shows.

### Switches

- **Global.** `settings.blocking.ads_and_trackers` in `tandem-settings`, on by default. A new `BlockingSettings` section, so older files load with it on. The switch is a row in Settings, and on the welcome's first step, so a new person sees it and can turn it off.
- **Per site.** A new `SitePermission::Ads` in `tandem-core`, kept in `<profile>/permissions.json` by `tandem-session` like the others. `Allow` means the site shows ads, so blocking is off there. `Deny` means it is on, whatever the global switch says. No entry means the global switch decides. It is keyed by the top page's origin, and every request in that page follows it. It is never a prompt, so it stays out of the prompt list.
- **Where the human sets it.** tandem has no per-site panel yet. The tab menu and the command bar get "Turn off blocking on this site" and "Turn on blocking on this site", which reload the page. A per-site panel can hold it later. Private windows keep their overrides in their private session, which is never saved.
- The copy follows `docs/brand.md`. Blocking makes no noise: no counter and no badge. It is the human's setting, so nothing about it uses the accent.

### Agents

- Agent tabs block too, with the same global switch and the same override for the site. An agent cannot change either. An agent that finds a site broken calls `tandem.requestHuman`, and the human turns blocking off for it.
- Measure what this does to snapshots. `just bench-size` runs on local fixture pages with no ads, so it should not move. Its job is to show nothing got worse. To see the gain, add a size case on a fixture news page whose ad slots use generic EasyList paths and class names, measured with blocking on and off.

## Consequences

Easier:

- Blocking ships before extensions, and works the same in the human's tabs and the agents'.
- Agents see fewer ad frames and slots, so snapshots get smaller and fewer clicks are `Obscured`.
- One engine for the whole process, read-only after it loads, so it is cheap to share across tabs.

Harder:

- Every subresource now passes through CEF's request handler. Measured on December 4 2026 (see [the request path](../performance.md#the-request-path-december-2026)): page commits, CPU and frames are the same with and without the handler. The filter costs about 2 ms of IO thread time per page, and the lists about 8 MB, which blocked ad frames pay back. CEF routes every request through its own proxy either way.
- The built-in lists age until background updates land. Each release ships fresh ones.
- A blocked request can break a site. The per-site switch is the way out, and the action log says nothing about it, so a broken agent task may take a human to notice.
- When extensions arrive, a human may run uBlock Origin Lite as well. The global switch lets them turn ours off.
- `build.rs` adds `adblock` and `flate2` as build dependencies, so `just hakari` runs, and a clean build takes longer.
