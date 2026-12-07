# 0066. The human opens chrome pages

- Status: proposed
- Date: 2026-12-07

## Context

The human wants `chrome://webrtc-internals` to debug Google Meet calls. The address bar treated only web, file, about, data, mailto and view-source input as URLs, so a typed `chrome://` address became a search. The engine already lets Chromium load `chrome` itself, so the block was only in the address bar. Smoke test item 21 already expected `chrome://crash` to load.

Some of these pages show what other tabs do. `webrtc-internals` lists every call's peers and streams, `media-internals` every player, `net-internals` network events. An agent must never see them. Agents could not load them already, since `navigate` takes only http, https, file, about and data. But once the human can open one, an agent could reach it in three ways: taking the human's tab with `takeTab`, going back or forward through a tab's history, or being handed back a tab the human moved to one. And any `about:` page other than `about:blank` may load as the `chrome://` page of the same name.

tandem tabs are Alloy style, which has only part of Chrome's WebUI. In a background run on CEF 158 these rendered: `webrtc-internals`, `media-internals`, `gpu`, `version`, `credits`, `net-internals`, `process-internals`. `crash` crashed the tab as it should. These stayed blank, as Chrome-only pages: `settings`, `history`, `downloads`, `extensions` (cef#3859, ADR 0047), `webrtc-logs`, `sandbox`.

## Decision

1. **The address bar opens `chrome://` pages.** `chrome` joins the schemes typed input accepts. It needs a page name, so `chrome:` alone stays a search. A `chrome://` address is never sent for search suggestions, recorded in history, loaded ahead or predicted. Those paths already took only web pages, and tests now hold it.
2. **Browser pages belong to the human.** `tandem_core::nav::is_browser_page` names them: `chrome`, `chrome-untrusted`, `chrome-extension`, `chrome-search` and `devtools` URLs, any `about:` page but `about:blank` and `about:srcdoc`, and the source of one. Three checks use it:
   - `navigate` refuses one, so an agent cannot load `about:gpu` either.
   - The broker leaves a tab on one out of `listHumanTabs` and refuses `takeTab` on it.
   - The engine refuses every agent call on a page showing one, and an action that lands on one, such as `back`, returns an error instead of what changed. `navigate` and history steps stay allowed, so the agent can leave.
3. **Blank pages stay blank.** A Chrome-only page such as `chrome://settings` opens an empty tab. A list of them would go stale with each CEF upgrade, so tandem does not keep one.

## Consequences

- The human can debug calls, media and the GPU in tandem as in Chrome.
- An agent cannot see a browser page however it gets there. A tab the human leaves on one is hidden from agents until the human moves it.
- `chrome://settings` and the like show an empty tab. If the human types them often, map them to tandem's own pages, such as Settings, in the address bar.
- Agents lose `about:` pages other than `about:blank`. None used them.
