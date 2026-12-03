# 0051. Site rules for agents

- Status: proposed
- Date: 2026-12-02

Builds on [0018](0018-space-profiles.md), [0031](0031-code-mode-is-the-only-way-in.md) and [0037](0037-agents-ask-before-what-cannot-be-undone.md).

## Context

The human has standing wishes about how agents treat a site: "never submit forms here", "don't touch the payment fields", "ask me before buying anything". Today they can only repeat them in each chat, and a new agent session starts without them.

ADR 0037 already stops every send, delete, payment and script for the human's answer. That is the hard floor. What is missing is a place to keep the human's wishes per site, so every agent working there knows them.

Wishes like these are many and varied. A fixed list of rule types would never cover them all, and most sites would never get one.

## Decision

### A rule is one line of text

A site starts with no rules. A rule is one line of plain text, such as "Never submit forms here", kept for a site. A site can have several.

A rule's site is a pattern:

- `bank.example` matches that host only, on any scheme and port.
- `*.bank.example` matches `bank.example` and every subdomain of it.

A pattern on a public suffix alone, such as `*.com`, is refused.

### Kept in the profile's database

Rules live in SQLite at `<profile>/site-rules.sqlite`, in a new crate, `tandem-site-rules`, built the way `tandem-history` is. One table:

```sql
CREATE TABLE site_rules (
  id       INTEGER PRIMARY KEY AUTOINCREMENT,
  site     TEXT NOT NULL,     -- pattern, as above
  text     TEXT NOT NULL,
  agent    TEXT,              -- the agent's name, or null for the human
  added_at INTEGER NOT NULL   -- unix seconds
);
CREATE INDEX site_rules_site ON site_rules(site);
```

The store is its own file, not a table in history, so clearing history never takes the rules with it. Each call reads the file, so the broker's store and the Settings pane's always agree. A profile holds a few dozen rules at most. Matching a URL to its rules is a pure function with unit tests.

The plain types, `SiteRule { id, site, text, added_by, added_at }` and `RuleAuthor`, go in `tandem-core`, since the store, the broker and the chrome read it. The agent command center reads rules through the store's `list()`.

The file is per app profile, as `permissions.json` is, so a dev checkout never touches the human's rules. Agent tabs use the Default space profile (ADR 0018), so one set of rules is enough for now.

### The agent sees them

The broker holds the store. The first time an agent reaches a site in a session, the tool response carries its rules in `site_rules`, even if the script returns something else. The action result also carries the brief for scripts that read it. The tab list shows current rules whenever the agent asks. A brief reads:

> rules for bank.example. Follow them:
> - Never submit forms here
> - Export is in the Download menu (added by claude)

A rule an agent added names it, so later agents can tell the human's rules from an agent's notes.

The text says to follow them, so `api.d.ts` does not declare the field. The tool description is held to 4096 characters, which Claude Code shows in full, and it had no room to spare.

### The agent can add one, and take back its own

`tandem.addSiteRule(text)`, with the tab optional as for every page method, saves a rule for the site the tab is on, as its exact host. The agent calls it when the human says "remember never to buy on this site", or on its own, to leave a note for the next agent after it got something wrong there. `tandem.removeSiteRule(text)` removes a rule the same agent added in the same session, on the same site, as when it saved the wrong one. `api.d.ts` declares both with no comment, for the same reason. Nothing else lets an agent touch rules:

- An agent can take back a rule it added in its current session while the original site and text still match. The human can edit or remove any rule in Settings.
- `api.d.ts` does not tell agents to note their mistakes. We see first whether they use it well unprompted.
- Text is trimmed to one line and capped at 200 characters. A site holds at most 20 rules.
- Recipes never replay it.
- Each rule an agent adds or removes shows in its trail, in mono like every step: `added a rule for bank.example: Never submit forms here`, `removed its rule for bank.example: ...`.

### The human manages them

Settings gets an Agents pane (since moved to the agents page of ADR 0050, as its Site rules, so everything about agents is in one place): every rule grouped by site, with who added it and when, and buttons to add, edit and remove. The pane's rows and wording are model code in `tandem-ui-mac/src/model/site_rules.rs`, with unit tests. Rules the human writes are in ink. The note that an agent added one is agent activity, so it is in the accent.

## Consequences

- The human says a thing once per site, and every agent working there is told.
- Rules are guidance, not enforcement. The agent reads them, but the broker cannot judge plain text, so a careless or tricked agent can ignore them. ADR 0037's card stays the hard stop for sends, deletes, payments and scripts.
- A hard switch, such as "agents never open this site", can come later as a column the broker checks. It is left out until it is needed.
- Agent results grow by a few lines the first time on a site with rules, and not at all on a site without them. `just bench-size` checks this.
- An agent can fill a site with rules it should not have added, and a hostile page can talk one into saving a misleading note that later agents read. Notes cannot get past ADR 0037's card. The trail shows each one, the brief names its agent, and the human removes them in Settings.
- Rules in named space profiles wait until agents get a space's profile of their own.
