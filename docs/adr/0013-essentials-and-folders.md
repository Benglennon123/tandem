# 0013. Essentials and folders

- Status: proposed, folders amended by [0045](0045-folders-in-the-tab-list.md)
- Date: 2026-11-26

## Context

Pinned tabs are the bookmarks (ADR 0009) and keep their page (ADR 0012). Two gaps remain, both of which Zen fills and tandem takes its tab feel from.

Some pages matter in every space: mail, calendar, chat. Pinning them in each space duplicates them, and their state drifts apart. Zen has Essentials: a grid of favicon tiles at the top of the sidebar, shared by every workspace.

A Pinned section with many tabs gets long. Spaces split pages by context, but inside one context a few pages still belong together: a trip, a project, a reading list. Zen has folders in its pinned area.

We used Zen only as a reference for behavior. The code is our own.

## Decision

Essentials:

- Essentials are a section, `Section::Essentials`, but they belong to the window. `Browser` holds them, not a `Space`. Every space shows the same tiles.
- They answer the section questions like Pinned: they keep their tabs on close, so a tile remembers its page, unloads on close and shows the return marker when it wanders off. Agent tabs never join. They cannot be cleared.
- Showing a tile makes it the active tab of the space you are in. You stay in that space. Each space may show a different tile, or none.
- Up to 12 tiles. The grid fits as many square tiles in a row as the sidebar allows, four at the default width. An empty grid takes no room. Since 2026-12-03 the grid is a fixed 4 by 2 or 3 by 3, picked in settings, and holds one full shape at most. Since 2026-12-04 there is no setting: slim tiles fill even rows that span the sidebar, up to 16. Since 2026-12-07 the grid holds 8, and an import no longer fills it: the human picks every Essential. See `docs/brand.md`.
- "Add to Essentials" and "Remove from Essentials" sit in the tab menu and the command bar. Dragging a row onto the grid adds it. Dragging a tile among the rows removes it. Removing puts the tab at the top of the active space's tabs.
- Cmd+1..9 count tiles first, left to right, then the space's pinned tabs, tabs and agent tabs, because that is the order on screen. Ctrl+Tab treats a tile shown in a space as that space's tab: it joins that space's recently used order and leaves it when it leaves the grid.
- The grid holds still while spaces slide, since it is the same in each.

Folders:

- A folder is a named, collapsible group inside one space's Pinned section. One level only.
- The pinned list stays the single order of pinned tabs. A folder names some of them. After every change, the folder's tabs gather where its first tab is. The rest of the model, session restore and Cmd+1..9 keep working on the flat list.
- A folder lives while it holds a tab. Moving its last tab out removes it. A closed tab remembers its folder's ID and name, so "Reopen closed tab" puts it back and makes the folder again if needed.
- "New folder with tab" pins the tab into a new folder and asks for a name with a native sheet. The folder menu offers "Rename folder…" and "Delete folder", which keeps the tabs pinned or closes them as one batch.
- A folded folder still shows its active tab, as Zen does.
- Dragging a tab onto a folder header or between its tabs puts it in. Dragging it elsewhere takes it out. Dragging a header moves the whole folder between top level entries.

Session:

- The session file goes to version 3. Essentials sit at the top level, as they belong to the window. Each space lists its folders, and each pinned tab names its folder by index. A space whose active tab is a tile records `active_essential`. Version 2 files have none of these and load with empty grids and no folders.

## Consequences

Easier:

- A page used everywhere lives once, keeps its state, and is one click or Cmd+1 away in any space.
- Long Pinned sections fold into named groups without a second bookmark system.
- The flat pinned list keeps the folder rules in one function, `model::folder::tidy`, and leaves the rest of the model unchanged.

Harder:

- A tab can be the active tab of several spaces at once. Removing a tile has to let go of it in every space but the one it lands in.
- Empty folders cannot exist. A folder you want to keep needs at least one tab.
- There is no multi-select yet, so "New folder with tab" makes a folder of one tab. More join by drag.
- Only the first window's Essentials are saved, as with the rest of the session for now.
