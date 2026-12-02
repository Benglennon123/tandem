# 0045. Folders in the tab list

- Status: proposed
- Date: 2026-12-02

## Context

[ADR 0013](0013-essentials-and-folders.md) put folders in the Pinned section only. A folder there pins every tab in it, so each tab keeps its page and unloads on close. That suits a reading list or a set of tools, but not a short task: a few tabs for one trip or one bug that belong together for a day and should close like any other tab when done.

Zen lets folders live among the unpinned tabs too. Arc keeps them pinned. We take Zen's reach and keep ADR 0013's rules for what a folder is.

## Decision

A folder may live in a space's Pinned section or in its tab list. It belongs to one section, the one its tabs are in. Everything ADR 0013 says about folders holds in both: one level, the section's list stays the one order, `model::folder::tidy` gathers a folder's tabs where its first tab is, a folder lives while it holds a tab, a folded folder shows its active tab.

`Section::holds_folders` answers which sections take folders: Pinned and Tabs. Agent tabs never join one, and Essentials are a grid.

A folder takes its section's rules for its tabs:

- In Pinned, its tabs keep their page and unload on close, as before.
- In the tab list, its tabs close like any other tab. Closing one removes it. "Reopen closed tab" puts it back in its folder, making the folder again if needed.

A folder in the tab list is kept:

- Auto-archive never takes a tab in a folder. It already took only loose tabs.
- "Clear", "Close other tabs" and "Close tabs below" close loose tabs only. "Clear" shows only when there is a loose tab to close.
- "Delete folder" with "Close its tabs" is the way to close a folder's tabs at once.

Idle unload does not look at folders. A tab in a folder unloads after its time off screen like any other, and loads again when shown.

Moving:

- "New folder with tab" makes the folder where the tab is: in the tab list for a tab there, in Pinned for a pinned tab. It no longer pins a tab to make a folder. A hold of one tab over another does the same, by the held tab.
- Dropping a tab on a folder header or between its tabs puts it in that folder, and pins or unpins it to match.
- Dragging a folder header moves the whole folder between top level entries of both sections. Crossing pins or unpins every tab in it, as dropping one tab does.
- The folder menu offers "Pin folder" in the tab list and "Unpin folder" in Pinned. Unpinning puts the folder at the top of the tab list, as unpinning a tab does. "Delete folder" keeps the tabs in place, loose: "Keep its tabs pinned" in Pinned, "Keep its tabs" in the tab list.
- A copy of a tab in a tab list folder, and a tab opened below one, join that folder.

Session:

- The session file goes to version 5. A tab in the tab list names its folder by index, as a pinned tab does. A folder's section is that of its tabs. Version 4 files have no folders in the tab list and load as before.

## Consequences

Easier:

- A group of tabs for one task stays together without pinning it, and closes like tabs once the task is done.
- A folder moves between Pinned and the tab list whole, so pinning a project is one drag or one menu entry.
- The tab strip lays out both sections with one function, and the sidebar with another, `layout::listed`.

Harder:

- A tab in a tab list folder never archives, so a forgotten folder stays until it is deleted.
- Bulk closes now skip some tabs in the Tabs section, which may surprise someone who expects "Clear" to empty it.
- Every section that holds folders must keep `tidy_folders` running after a change to its list.
