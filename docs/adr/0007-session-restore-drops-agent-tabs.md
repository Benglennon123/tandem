# 0007. Session restore drops agent tabs

- Status: proposed
- Date: 2026-11-26

## Context

tandem saves the chrome model to the profile and restores it on launch: spaces, tabs, pinned tabs, order, the active tab and space, and the sidebar. Agent tabs need a rule of their own.

An agent tab belongs to one MCP connection. After a relaunch that connection is gone, the broker starts empty, and tab IDs are new. Nothing can own the tab again. Restoring it as an agent tab would show accent color for work no agent is doing, which breaks the brand rule that color means agent.

The other choice is to restore agent tabs as human tabs. Agents open many short lived tabs, so that would fill the human's tab group with pages they never chose.

## Decision

- Agent tabs are not saved. Only pinned tabs and the human's tabs are.
- This holds for every control state, including agent tabs the human took over. The human can pin or move a page they want to keep.
- If a space's active tab was an agent tab, its first saved tab becomes active on restore.
- The agent group's collapsed state is saved, so the group looks the same when agents return.
- The file is `<profile>/session.json` with a `version` field. Writes are debounced on a background thread and land through a temp file and a rename. A file with another version, or one that does not parse, is moved to `session.json.bad` and the browser starts fresh.
- Only the active tab loads at launch. Every other tab gets its page view the first time it is shown.

## Consequences

Easier:

- A relaunch never shows agent activity that is not happening.
- The saved file holds plain URLs and titles, with no broker state to keep in sync.

Harder:

- Work an agent left open is lost on quit. A later record can add a way for the human to keep an agent tab before quitting.
- Favicons, history and closed tabs are not saved yet. Unloaded tabs show the letter badge until they load.
