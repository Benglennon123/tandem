# 0076. Developer tools dock in the tab

- Status: proposed
- Date: 2026-12-11

## Context

tandem is a browser for developers, so DevTools must feel as good as Chrome's. Until now they opened in a bare Alloy window of a fixed size, titled "DevTools". F12 did nothing. Chrome docks DevTools beside the page, opens them with F12, and remembers where they sit.

Alloy has no docking of its own. CEF's DevTools frontend also hides its dock side menu, since CEF does not handle the frontend's dock messages.

## Decision

The engine makes DevTools inside a view of its own that belongs to no window, as it does for a call's picture in picture window. It reports `DevToolsEvent::Opened` with that view, and `Closed` when they go. Its `do_close` takes the DevTools browser's view out, so CEF finishes closing without closing the window the view is in.

The app places that view with a `DevToolsDock`: along the page's right edge, along its bottom, or in a window of its own. A one point rule sits between page and tools, and the human drags it to resize. Docked tools keep their size in points as the window resizes, as Chrome's do. Moving between sides moves the view, so the tools keep their state.

F12 and ⌥⌘I open and close DevTools. ⌥⌘J opens the console. "Move developer tools" moves them right, then bottom, then to a window. It has no key, since ⌘⇧D duplicates a tab, but the human can give it one. Where DevTools sit and their size are kept in `<profile>/devtools.txt`.

No CEF patch is needed.

## Consequences

- DevTools open where developers expect, inside the tab, and switch away with it.
- The frontend's own dock side menu stays hidden. Moving DevTools is a tandem command, not a menu inside DevTools. Wiring the frontend's dock messages would need a CEF patch.
- F12 is the only bare key besides Escape. It types nothing, so it steals no typing from pages, but a page can no longer see F12.
- The zoom indicator stays at the tab view's top right, over docked tools on the right.
