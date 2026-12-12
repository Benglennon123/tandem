# 0077. Developer tools dock in the tab

- Status: proposed
- Date: 2026-12-11

## Context

tandem is a browser for developers, so DevTools must feel as good as Chrome's. Chrome docks DevTools beside the page, opens them with F12 and remembers where they sit.

CEF 158 opens DevTools only as Chrome's own DevTools window, even for tandem's Alloy tabs. On macOS that window refuses a parent view (CEF issue 3294), so it cannot dock, and asking crashes the app. It also looks out of place: a Chrome window over a native one.

## Decision

tandem opens Chromium's DevTools page itself. `devtools://devtools/bundled/devtools_app.html` loads in an Alloy browser of its own, made inside a view that belongs to no window, as a call's picture in picture window is. The engine reports `DevToolsEvent::Opened` with that view, and `Closed` when it goes.

The page talks to tandem over a WebSocket, through `?ws=`. `devtools_bridge` listens on 127.0.0.1 on a free port. Each open DevTools gets a random 128 bit path. Only the origin `devtools://devtools` may connect, one connection per path at a time, and its messages reach that one page and no other. No Chromium debugging port opens. The DevTools browser may load only `devtools://` pages and opens no windows.

The bridge passes messages through the page's one in-process DevTools channel, which agents and the password manager share. The frontend's call IDs move up by a billion on the way in. Only replies in that range go back to it, and events go to everyone. The wire is in `devtools_wire`, pure and tested. When the frontend goes, the bridge disables the domains it enabled, resets auto-attach, which it set to wait for the debugger, and clears emulation. While an agent's session listens, the domains the agent needs stay on.

Inspect element waits until the frontend has the document, then asks for the node at the point and hands the frontend its own `Overlay.inspectNodeRequested` event.

The app places the view with a `TabStage`: along the page's right edge, along its bottom, or in a window of its own. A one point rule sits between page and tools, and the human drags it. Docked tools keep their size in points as the window resizes, as Chrome's do. Moving between sides moves the view, so the tools keep their state.

F12 and ⌥⌘I open and close DevTools. ⌥⌘J opens them on the console. "Move developer tools" moves them right, then bottom, then to a window. It has no key, since ⌘⇧D duplicates a tab, but the human can give it one. Where DevTools sit and their size are kept in `<profile>/devtools.txt`.

The device view shows the page at another screen's size, as Chrome's device toolbar does. ⌘⇧M turns it on. A quiet bar over the page picks a phone or tablet, or Responsive, shows the size and turns it. The page sits at that size on the desk, drawn smaller when it does not fit. A responsive page has grips on its right and bottom edges to drag its size. A device tells the page its viewport, pixel density, touch and user agent through `Emulation` calls on the page's channel. The DevTools bridge puts them back after its cleanup. The last device is kept in the same file. DevTools and the device view share one `TabStage` per tab: DevTools take their side, and the device view works in the room left.

No CEF patch is needed.

## Consequences

- DevTools open where developers expect, inside the tab, and switch away with it.
- A local port is open while DevTools are. Reaching a page through it takes the random path and the DevTools origin, which other local programs cannot fake through a browser. A program that reads tandem's memory could find the path, but such a program owns the session anyway.
- The frontend runs hosted, without Chrome's embedder. Its own dock side menu, opening a local folder as a workspace, and saving files from DevTools are missing. Its settings live in the profile's storage for the DevTools origin.
- The frontend shares the page's channel with agents. With both on one tab, the frontend's auto-attach and the agent's frame sessions can see each other's frames.
- F12 is the only bare key besides Escape. It types nothing, so it steals no typing from pages, but a page can no longer see F12.
- The zoom indicator stays at the tab view's top right, over docked tools on the right.
- A device's user agent applies to the next request. As in Chrome, reload to get the server's mobile page.
- The device view's sizes are not typed in yet. Pick a device or drag a responsive page.
