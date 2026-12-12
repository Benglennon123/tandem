# 0077. Developer tools dock in the tab

- Status: proposed
- Date: 2026-12-12

## Context

tandem is a browser for developers, so DevTools must look and work as Chrome's do. In Chrome, F12 docks DevTools beside the page. DevTools draw their own split, their dock side menu and the device toolbar, and remember all of it.

CEF 158 opens DevTools only as Chrome's own DevTools window, even for tandem's Alloy tabs. On macOS that window refuses a parent view (CEF issue 3294), so it cannot dock, and asking crashes the app. It also looks out of place: a Chrome window over a native one.

## Decision

tandem opens Chromium's DevTools page itself. `devtools://devtools/bundled/devtools_app.html?...&can_dock=true` loads in an Alloy browser of its own, made inside a view that belongs to no window, as a call's picture in picture window is. The engine reports `DevToolsEvent::Opened` with that view, and `Closed` when it goes.

Chromium gives any `devtools://` page Chrome's own embedder bindings, so this is the frontend Chrome shows. It keeps its settings in the profile, docks itself and draws its panels, split, dock menu and device toolbar. But the bindings tell no one where the page goes. So the DevTools browser is flagged in its extra info, and its renderer gives the page `devtools_host/host.js` before its own scripts. It wraps the few embedder calls tandem must act on: `setInspectedPageBounds`, `setIsDocked`, `closeWindow`, `bringToFront` and `openInNewTab`. They reach tandem as `PageBounds`, `Docked` and `OpenUrl` events, or close DevTools.

The protocol and those calls travel over a WebSocket to `devtools_bridge` on 127.0.0.1, on a free port. Each open DevTools gets a random 128 bit path, and its host uses the same path with `/embedder`. Only the origin `devtools://devtools` may connect, one connection per path at a time, and its messages reach that one page and no other. No Chromium debugging port opens. The DevTools browser may load only `devtools://` pages and opens no windows.

The bridge passes protocol messages through the page's one in-process DevTools channel, which agents and the password manager share. The frontend's call IDs move up by a billion on the way in. Only replies in that range go back to it, and events go to everyone. The wire is in `devtools_wire`, pure and tested. When the frontend goes, the bridge disables the domains it enabled, resets auto-attach, which it set to wait for the debugger, and undoes every setting it changed: device size, touch, user agent, throttling, emulated media and overrides, in each frame it changed them in. It also resets the page's zoom. The page is then as it was before DevTools opened. The frontend resets the zoom only when the device changes, so the bridge also resets it the first time the frontend sets a device size. A page pinched in before DevTools opened in device mode would otherwise stay zoomed in. While an agent's session listens, the domains the agent needs stay on.

Inspect element waits until the frontend has the document, then asks for the node at the point and hands the frontend its own `Overlay.inspectNodeRequested` event.

The app places them with a `DevToolsDock`. Docked, the DevTools view fills the tab's view and the page sits above it where `PageBounds` says: beside DevTools' panels, or inside the device toolbar's frame. Undocked, DevTools move to a window of their own and the page has the tab again. Moving between them moves the view, so DevTools keep their state.

F12 and ⌥⌘I open and close DevTools. ⌥⌘J opens them on the console. Inside DevTools, their own keys work, such as ⌘⇧M for the device toolbar.

No CEF patch is needed.

## Consequences

- DevTools look and work as Chrome's do, inside the tab, and switch away with it.
- A local port is open while DevTools are. Reaching a page through it takes the random path and the DevTools origin, which other local programs cannot fake through a browser. A program that reads tandem's memory could find the path, but such a program owns the session anyway.
- Chrome's embedder bindings run with a delegate that does nothing, so anything else they would ask of a Chrome window does nothing in tandem: opening a local folder as a workspace, for one.
- tandem's menu shortcuts come before DevTools' own. ⌘⇧D, which docks DevTools to the last side in Chrome, duplicates the tab instead. The dock menu in DevTools moves them.
- The frontend shares the page's channel with agents. With both on one tab, the frontend's auto-attach and the agent's frame sessions can see each other's frames.
- F12 is the only bare key besides Escape. It types nothing, so it steals no typing from pages, but a page can no longer see F12.
- The zoom indicator stays at the tab view's top right, over docked DevTools on the right.
