# 0012. Pinned tabs keep their page and unload on close

- Status: proposed
- Date: 2026-11-26

## Context

ADR 0009 makes pinned tabs the bookmarks. A bookmark points at one page. A pinned tab is also a live tab, so it wanders: you open mail, click into a thread, then a settings page. After a while the pinned tab no longer holds the page you pinned.

Closing was the other gap. Before this change, closing a pinned tab removed it, as for any tab. With pinned tabs as the bookmarks, ⌘W on a pinned tab deleted a bookmark. Zen, which tandem takes its tab feel from, unloads a pinned tab on close instead and keeps it in place.

## Decision

- A tab remembers the URL it was pinned on, its pinned page. Pinning sets it. Unpinning clears it.
- When a pinned tab's URL differs from its pinned page, ignoring the fragment and a trailing slash, its row shows a small return arrow in ink-3. Clicking it, or "Back to pinned page" in the tab menu, loads the pinned page. "Replace pinned page with current" makes the current page the pinned one.
- Closing a pinned tab, by ⌘W, the close button, middle click or the tab menu, unloads it. The row stays where it is, back on its pinned page. Its page view is dropped and loads again when the tab is next shown. If it was showing, the next tab shows.
- To remove a pinned tab, unpin it and close it, or pick "Remove pinned tab" in the tab menu. That goes on the closed tab stack, so "Reopen closed tab" brings it back pinned, with its pinned page.
- The pinned page is saved with the session. This is session file version 2. A version 1 file migrates on load: each pinned tab's saved URL becomes its pinned page.
- The rule lives on `Section::keeps_tabs`, so a later section of kept tabs, such as an Essentials grid, gets the same behavior by answering true.

## Consequences

Easier:

- A pinned tab behaves like a bookmark that remembers where it points, and ⌘W never deletes one by accident.
- Unloading frees the page's memory without losing the tab.

Harder:

- Removing a pinned tab takes a deliberate step: unpin, or the tab menu.
- An unloaded pinned tab loses its back and forward history and any page state. It comes back as a fresh load of its pinned page.
