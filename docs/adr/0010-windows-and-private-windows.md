# 0010. Windows and private windows

- Status: proposed
- Date: 2026-11-26

## Context

The chrome assumed one window. People want a second window for a second task, and a private window for browsing that leaves nothing behind. Agents work in the same browser, so we must decide where agent tabs appear and make sure agents never see private browsing.

Spaces already group tabs inside a window. A window model has to say how the two fit together.

## Decision

### Windows own their tabs

- Every window has its own `Browser` model: its own spaces, tabs, sidebar, command bar, find bar and downloads shelf. A tab lives in exactly one window.
- `tandem-ui-mac::model::windows::WindowList` tracks the open windows, their kind and the order the human focused them in. It is plain data and unit tested.
- `tandem-ui-mac::mac::BrowserWindows` owns every `BrowserChrome` and routes what crosses windows. A window's controller never calls it while its own state is borrowed. It queues a request and flushes it afterwards.
- The menu bar is one for the app. Window commands open windows. Every other command, and menu validation, goes to the window the human focused last.
- ⌘N opens a window. ⇧⌘N opens a private window. ⇧⌘W closes a window. The app quits when the last window closes.
- Settings that apply to the chrome, such as the search engine, apply to every window, including ones opened later.

### Windows and spaces

- A new normal window starts with the same space names as the last normal window, each empty. Spaces feel the same in every window, but their tabs stay where they are.
- Spaces are not synced between windows after that. Adding or renaming a space affects one window. Syncing spaces, or pinned tabs, across windows is a later decision.
- A private window has one space, "Private".

### Moving tabs between windows

- Drag a tab out of the sidebar and let go over another window. It joins that window's active space and becomes active there. Agent tabs join the agent group, others the tab group.
- Let go over the desktop and the tab gets a window of its own, unless it was already its window's only tab.
- A window whose last tab leaves closes.
- The page is not reloaded. All windows share one map of CEF browsers keyed by `TabId`, and the tab's `NSView` moves to the new window.
- Tabs move only between windows of the same kind. A CEF browser cannot change its request context, and a private tab must never become visible to agents.

### Agent tabs

- An agent's tab opens in the most recently focused normal window, never a private one.
- With only private windows open, a normal window opens behind them for the agent. The human's window keeps focus.
- Links from other apps follow the same rule: they open in a normal window.

### Private windows

- All open private windows share one in-memory CEF request context (`tandem-engine-cef::private::PrivateContext`). Its cache path is empty, so Chromium keeps cookies, cache and storage in memory and writes nothing to disk. Sharing one context is what lets a tab move between private windows. Script popups inherit their opener's context, so they stay private too.
- They also share one private `SessionId` from `SessionStore::open_private`. The store never writes a private session to the profile.
- When the last private window closes, the context is released and `SessionStore::close_private` drops the session's cookies. The next private window starts clean.
- Private windows are never saved to the session file, so they do not come back on relaunch.
- Private windows record no history (ADR 0009). Only normal windows get the history store.
- Private tabs never reach the broker. Only normal windows receive agent tabs, and the broker only opens tabs on its own default session. So agents cannot list, read or open private tabs.
- The visual difference is calm. The window and sidebar sit on `private-paper`, a shade deeper than `paper`. A "Private" label in `ink-2` sits beside the wordmark, and the empty state says nothing is saved and agents can't see it. No accent: color means agent.

## Consequences

- Two windows can hold two tasks without spaces getting crowded.
- Private browsing is isolated from disk and from agents by construction, not by a filter.
- Each window keeps its own space list, so a space added in one window does not appear in another. That may surprise people who expect spaces to be global.
- The session file (ADR 0007) saves the first window only. Other normal windows are not restored on relaunch yet. Saving every window needs a new session file version.
- The broker does not report agent tabs to the chrome yet. `BrowserWindows::open_agent_tab` is the routing point that wiring should call.
- `tandem-session` private sessions are not yet synced with CEF's cookie manager. Nothing is today. When that sync lands, private windows must sync with their private session only.
- Moving a tab between windows relies on CEF following its parent `NSView` into another window. If a CEF update breaks that, a move can fall back to a reload in the new window.
