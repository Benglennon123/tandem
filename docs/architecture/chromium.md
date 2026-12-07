# How tandem reaches into Chromium

Every tab runs in Chromium through CEF. Stock CEF gives an embedder less than Chrome has: no preconnect, no prerendering, no screen picker, no way to copy a page's frame without DevTools, and no H.264 or AAC in the official download. tandem gets what it needs in five ways, from the lightest to the heaviest. It reaches for a patch only when a measured limit sits inside CEF or Chromium. Start with the [overview](../architecture.md).

All of it lives in `crates/tandem-engine-cef`. Nothing outside that crate sees CEF types or DevTools JSON.

```mermaid
flowchart TB
    E["tandem-engine-cef"]
    E --> S["1. Switches<br/>set at launch"]
    E --> H["2. Handlers<br/>in the browser process"]
    E --> R["3. Code and messages<br/>in each renderer"]
    E --> D["4. In-process DevTools<br/>agent tabs only"]
    S --> C[("Chromium through CEF")]
    H --> C
    R --> C
    D --> C
    P["5. cef-patches"] -. "compiled in" .-> C
```

Lightest first. Each layer is tried before the next.

## 1. Switches and features

The browser process starts with a fixed set of Chromium switches and features, in `switches.rs`. They need no rebuild.

| Switch or feature | Why |
| --- | --- |
| `BackForwardCacheSize:cache_size/2` | Two pages per tab in the back/forward cache, not six. Going back once or twice stays instant, for less memory. See [performance](../performance.md#the-backforward-cache) |
| `UseSCContentSharingPicker`, `SCContentSharingPickerAnySource` | Screen sharing through the macOS picker, with patch 0006 |
| `--enable-cef-prerender` | Turns on patch 0005 |
| Off: `MacAppCodeSignClone` | Its hard link made macOS check the whole executable again, about 400 ms before `main`. See [launch findings](../performance.md#launch-findings) |
| Off: the in-page permission elements and `WebAppInstallation` | A second grant from them ends the app in a Chromium CHECK. Pages fall back to `getUserMedia` |
| Off: `FedCm` | CEF has no FedCM dialog, and a page asking for one crashed the browser process. Google's sign-in falls back to its own popup |

`TANDEM_CHROMIUM_SWITCHES` adds switches for a run, to try one before it ships. See [Chromium switches](../performance.md#chromium-switches).

## 2. Handlers in the browser process

CEF calls into tandem in the browser process: before a navigation, on each request, on load, on a dialog, a download, a permission or a crash. Each handler is one file under `embed/`, registered in `embed/client.rs` only. Most of what a tab does is here, such as ad blocking (`blocking.rs`), the `Sec-Purpose` header on a page loading ahead (`ahead_request.rs`), noting `Cache-Control: no-store` for the last frame (`no_store.rs`), and the problem pages. See [pages](pages.md).

Where CEF has no call at all, tandem builds one from what it does have. CEF has no preconnect, so `preconnect.rs` looks the host up with `resolve_host` and sends a cookie-bearing `HEAD` for the site's root. That leaves a warm, TLS-ready socket in the pool the next navigation draws from.

## 3. Code in the renderer

tandem runs its own code in every renderer, through CEF's render process handler (`notify.rs`). That is how it learns what only the page knows, and how it adds scripts before the page's own run.

- **Extra info.** Each browser is created with a dictionary the renderer reads once, keyed by feature: `tandem.link_ahead`, `cef.prerender`, `tandem.timing`, `tandem.tailors`, `tandem.passkeys`, `tandem.media`, `tandem.nearby`. A human's tab gets link ahead and timing. A private window or an agent's tab does not.
- **Scripts before the page.** From `on_context_created`, the renderer adds `link_ahead/ahead.js`, `page_timing/timing.js` and approved tailors to each main frame, before any page script runs.
- **Process messages.** Named messages carry questions and answers between the processes.

| Message | Asks or tells | Used for |
| --- | --- | --- |
| `tandem.ping` and `tandem.pong` | Is the page's script thread alive? | The hang watch, every second |
| `tandem.place?` and `tandem.place` | How far is the page scrolled? | Putting an unloaded tab back where it was |
| `tandem.frame?` and `tandem.frame` | Is a password or code field in use? | Whether a last frame may be kept |
| `tandem.pid?` and `tandem.pid` | Which process hosts this frame? | Memory by site, and which tabs to unload under pressure |
| `tandem.timing` | Interaction to next paint and long frames, by site | [Responsiveness](../performance.md#responsiveness) |
| `tandem.link_ahead.*` | An agent took or gave back the tab | Link ahead stops and starts |
| `cef-speculation` | Prefetch or prerender this link | Pages whose CSP refuses an inline rule, with patch 0005 |
| `tandem.tailors`, `tandem.passkeys`, `tandem.notify` | Tailor changes, WebAuthn calls, `new Notification` | [Tailors](pages.md#tailors), [passkeys](pages.md#passkey-flow) |

A page never sees a URL or a site from another page this way. What reaches telemetry or logs is a registrable domain at most.

## 4. In-process DevTools

Agents drive their tabs through the page's own DevTools protocol, sent in process with `send_dev_tools_message` (`embed/devtools.rs`). There is no remote debugging port. Input, accessibility trees, network events and frame sessions all come from here. See [how agents drive tandem](agents.md#action-flow).

The human's tabs never get a DevTools session. A session changes how Chromium treats a page: it refuses to prerender there, and it held renderer and GPU memory after each use. That is why the last frame needed a patch rather than `Page.captureScreenshot`.

## 5. Patches to CEF and Chromium

The patches live in `scripts/release/cef-patches/`, each with a note at its top on what it changes and why. `just build-cef-codecs` builds CEF from source with them, for dev builds and releases alike. A build on the official CEF download still runs, without what the patches add. How to build, iterate on a patch and upgrade CEF is in [CEF with H.264 and AAC](../cef-codecs.md).

| Patch | What it opens up | Record |
| --- | --- | --- |
| `0001` to `0004` | H.264 and AAC decoded by macOS, through VideoToolbox and AudioToolbox, with no FFmpeg decoder shipped. Twitch, X, Reddit and plain `.mp4` play | [codecs](../cef-codecs.md#the-patches) |
| `0005` | Prerendering in Alloy browsers. CEF refuses it everywhere, since its frame tracking took a prerendered page for the tab's main frame. The patch keeps that page out of the tab's frame and callbacks until it shows, and adds the `cef-speculation` message | [ADR 0064](../adr/0064-prerender-links-on-hover.md) |
| `0006` | `getDisplayMedia` opens the macOS screen picker, not the whole main display | [ADR 0067](../adr/0067-screen-sharing-through-the-macos-picker.md) |
| `0007` | `Tandem.captureSurface`, a DevTools method the controller answers itself without attaching. It copies the page's surface as Chrome does for tab thumbnails. Capturing frames went from +80 MB to +8 MB on the instant bench | [ADR 0061](../adr/0061-last-frame-on-for-everyone.md) |

The rules for a patch:

- Only for a measured limit inside CEF or Chromium. Try a switch, a handler or renderer code first.
- Small, and off unless a switch, feature or extra info key turns it on, so stock behaviour stays the default.
- Every CEF upgrade reapplies them. A patch that no longer applies stops the build before hours of compiling. Run `just prerender-check` after an upgrade.
- If CEF lands the fix upstream, such as CEF issue #3846 for prerendering, the patch goes.

## What each part makes possible

| Feature | Switch | Browser process | Renderer | DevTools | Patch |
| --- | :-: | :-: | :-: | :-: | :-: |
| [Link prefetch on press and hover](speed.md#links) | | | yes | | |
| [Link prerender on hover](speed.md#links) | yes | | yes | | 0005 |
| [Command bar warm and load ahead](speed.md#the-command-bar) | | yes | | | |
| [Sidebar rows load ahead](speed.md#the-sidebar) | | yes | | | |
| [Last frame on return](speed.md#coming-back-to-a-tab) | | yes | yes | yes | 0007 |
| [Back and forward](speed.md#back-and-forward) | yes | | | | |
| Scroll place after unload | | | yes | | |
| Hang watch and memory by site | | yes | yes | | |
| Agent actions and snapshots | | | | yes | |
| Video and audio codecs | | | | | 0001 to 0004 |
| Screen sharing picker | yes | | | | 0006 |
