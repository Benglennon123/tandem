# 0015. Imports land in history

- Status: proposed
- Date: 2026-11-26

## Context

`tandem-import` reads bookmarks and history from Safari and Chrome and writes them to `<profile>/import/<browser>.json`. Nothing read those files, so an import changed nothing the human could see. ADR 0009 left imported bookmarks without a home.

Other browsers, Zen among them, import on first run so the new browser already knows the human's sites. tandem should feel the same on day one, without growing a bookmarks feature that ADR 0009 ruled out.

## Decision

- Imported history merges into `history.sqlite` as the human's visits. Counts add, the newest visit wins, and a page keeps its title unless it had none. Each page gets one visit row at its last visit, so clearing a time range treats it like any other page.
- Imported bookmarks go in a `bookmarks` table in the same file. They are search results only. The command bar matches them by URL, title and folder, with no visits, so they rank below pages the human uses. They never show in the history view or before anything is typed.
- An `imports` table records each merged import by browser and time. Merging is idempotent. Clearing history keeps that record, so a cleared import never comes back.
- The settings import merges right after it reads. Launch merges any stored import that was not merged yet, on its own thread and connection.
- `tandem-history` knows nothing about other browsers. `tandem-import` turns its files into a `tandem_history::Import`.
- The history schema moves to version 2. Version 1 files gain the two tables on open.

## Consequences

Easier:

- The command bar suggests the human's old sites from the first launch.
- A first-run setup can reuse the same import and merge, and can suggest Essentials from the most visited imported pages.

Harder:

- Imported bookmarks have no place to browse them. That is on purpose. A page worth keeping should become a pinned tab.
- Importing the same browser again would add its visits a second time. Each browser imports once, so this does not happen today.
- ⌘⌫ only works in the history view, which does not list bookmarks. Removing a page there also removes its bookmark.
