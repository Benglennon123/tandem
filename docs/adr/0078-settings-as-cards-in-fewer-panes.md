# 0078. Settings as cards in fewer panes

- Status: accepted
- Date: 2026-12-12

## Context

Settings had grown to twelve panes in one flat list. Several held one or two controls: Search had two, Default browser one button, Updates one switch. Every switch carried a paragraph under it, so Privacy and Tabs read as walls of text. Checkboxes sat on the left with text under them, menus on the right, and buttons wherever they landed. The list's "Settings" heading, the pane's title and a subtitle line said the same thing three times.

## Decision

Settings keep their place on the page sheet (ADR 0020), with a new layout and order.

- Eleven panes in three groups. General, Appearance, Tabs, Agents and Privacy come first, with no header. "Your things" holds Passwords, Import, Shortcuts and Tailors. "tandem" holds Account and About.
- Thin panes merge. General holds the default browser, search and links from other apps. Privacy holds ad blocking, the reports and the site permissions. Agents holds agent activity, replays and agent history. About holds the version, updates and the licenses.
- A search field heads the list. It finds a pane by its name or by the settings it holds, and turns to the first it finds.
- Each pane is cards of one row per setting: name on the left, at most one short hint, the control on the right. On and off is a native switch.
- The "Settings" heading and the subtitle line go. Done moves to the foot of the list.

`mac/settings/form.rs` builds the cards and rows, so a new setting is one row, not new layout code. `mac/settings/stack.rs` stacks sections into one pane, so the welcome can still show search, the default browser, permissions and the reports on their own.

## Consequences

- A setting is found by its name in the search, or by a short walk down a shorter list.
- Every pane reads the same way, and a new setting costs a few lines.
- The long explanations are gone from the page. Anything a person needs to know before they switch something must fit one line, or go in the docs.
- The welcome's steps take the card look too, since they share the sections.
