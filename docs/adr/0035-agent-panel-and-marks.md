# 0035. The agent panel, and agents' marks

- Status: accepted
- Date: 2026-11-30

## Context

An agent tab's controls lived in a floating pill, with the trail and the replay in cards hung under it. The pieces competed with the page, and every agent looked the same: a mono name, the same accent. With several agents at work it was hard to tell at a glance whose tab was whose.

## Decision

- One panel, docked beside the page across from the sidebar, holds the agent's controls, its steps and its replay. It folds to a narrow rail. It is warm charcoal in both modes.
- The panel's header names the agent in the serif, beside its mark. A known maker's word in the MCP client name picks a mark from Simple Icons, drawn as a vector in the maker's color, or in `ink` when that color is too dark for the panel. Any other agent gets tandem's open ring with its initial.
- Known agents show their maker's name. Others show their client name without words like "mcp" and "client".
- OpenAI's mark is left out, since it was taken out of Simple Icons at OpenAI's request. Codex shows the ring.

## Consequences

- The serif and a maker's color now appear in the chrome, each in one place. `docs/brand.md` says where.
- New agents need a row in `model/agent_mark` and their mark from Simple Icons. Until then they get the ring, so nothing breaks.
- The marks are trademarks. Shown only to name the agent at work, which should be fine, but check makers' brand terms before a public release.
