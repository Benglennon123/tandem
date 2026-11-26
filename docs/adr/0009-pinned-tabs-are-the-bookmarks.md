# 0009. Pinned tabs are the bookmarks, history lives in SQLite

- Status: proposed
- Date: 2026-11-26

## Context

tandem needs to remember pages: the ones the human comes back to every day, and every page anyone visited. Most browsers split this into a bookmarks tree and a history list.

The sidebar already has a place for pages kept within reach. Each space has a pinned group above its tabs, for mail, calendar, docs. ⌘D pins and unpins. Session restore (ADR 0007) saves pinned tabs with the rest of the session and restores them on every launch. A pinned tab stays one keystroke away, is grouped by space, and its title and favicon stay current.

A separate bookmarks tree would be a second answer to the same question. It needs its own UI, its own shortcut and its own folders, which spaces already cover. The brand asks for a few good choices over many settings.

History is different. It grows without bound, needs search and ranking, and needs deletes that touch many rows at once. A JSON file rewritten on every change does not fit that.

## Decision

- No separate bookmarks. Pinned tabs fill that role. A page worth keeping is a pinned tab in the space it belongs to.
- Pinned tabs persist through session restore. They are not saved a second time anywhere else. Session restore always runs, so pinned tabs always come back.
- History goes in a new crate, `tandem-history`, as one SQLite file at `<profile>/history.sqlite`. It uses the workspace `rusqlite`, linked against the SQLite that ships with macOS.
- One row per page: URL, title, human visits, agent visits, last visit time and last visitor. One row per visit: time and visitor. Visitor is the human, or an agent by name.
- The chrome records a visit when a visible tab's page commits a new top-level URL. Only `http`, `https` and `file` pages are kept. A tab counts as the agent's while the agent has control, and as the human's otherwise.
- The command bar ranks history by frecency: visits times a weight for the age of the last visit. An agent visit counts a quarter of a human visit, so pages an agent crawled do not crowd out the human's own sites. Frecency only nudges the fuzzy match score. It never beats a clearly better match.
- ⌘Y opens the command bar on history, newest first, with search. ⌘⌫ removes the highlighted page. ⇧⌘⌫ asks whether to clear the last hour or all history. Clearing keeps open tabs, pinned tabs and cookies.

## Consequences

Easier:

- One concept for kept pages, already visible in the sidebar and saved by one owner.
- History search, ranking and range deletes are plain SQL.

Harder:

- There are no folders of saved links outside spaces. Someone with hundreds of bookmarks has to use spaces or history search.
- A pinned tab drifts from the page it was pinned on. [ADR 0012](0012-pinned-tabs-keep-their-page-and-unload-on-close.md) has it remember that page, and closing it unloads it instead of removing it.
- Bookmarks that `tandem-import` brings in from Safari and Chrome have no home yet. A later change can offer them in the command bar, or as pinned tabs.
- Light engine tabs that agents drive through the broker are not recorded yet. Only visible tabs are. Recording them needs a hook in the broker.
