# 0037. Agents ask before what cannot be undone

- Status: proposed. Where the ask shows is amended by [0059](0059-approvals-ask-in-the-agent-panel.md). How the agent waits is amended by [0065](0065-agents-wait-for-the-humans-answer.md)
- Date: 2026-11-30

Builds on [0008](0008-page-prompts-pause-the-agent.md) and [0028](0028-agents-take-the-humans-tabs.md).

## Context

Agent tabs share the human's logins, and agents can take the human's own tabs. So an agent can send a message, post, pay, delete or create something in the human's name. A wrong click, or a prompt injection on a page, can do that with no way back. Nothing asked the human first.

`tandem.evaluate` runs the agent's JavaScript in the page. It could click anything without the broker seeing it, and it could read tokens and send them out. `docs/architecture.md` listed guard rails for it as a to do.

## Decision

- The broker judges every action before it runs (`tandem-broker/src/guard`). A commit is:
  - a click on a button, link or menu item whose name starts with a commit word (send, post, reply, delete, create, submit, confirm and more) or holds a commit phrase ("cancel subscription")
  - a payment ("Place order", "Pay", "Buy now")
  - Enter in a field for writing a message
  - accepting a `confirm` that speaks of deleting, sending or paying
- A click by ref is judged by the role and name the agent was shown. A click at a point is judged by the control under it: the broker first asks the engine for a snapshot with `at` set. The engine finds the element on top with `elementFromPoint` and climbs its accessibility chain to the nearest control.
- A commit is held, not run. The tab moves to `Control::AwaitingApproval` with an `Ask`, and the agent gets `needs_approval`. A card over the page asks the human: Allow, Allow on this site, or Don't allow. The card leaves the page readable and never takes keyboard focus, so a Return meant for the page never allows anything.
- Once allowed, the broker runs the held action itself, so the agent cannot swap in another. "Allow on this site" lets that agent's commits on the site through until it disconnects. A payment is only ever allowed once.
- `evaluate` asks once per site: Allow once, Always allow or Don't allow. Always and never are kept in the profile's `permissions.json` as `agent_scripts`.
- Taking over the tab drops what was held. The agent's next result, and `listTabs` as `note`, say what the human chose.
- `TANDEM_APPROVALS=0` turns all of this off, for test runs on fixture sites with a temp profile. agentbench and `scripts/check/agent-check.py` set it. The app logs a warning when it is off.

## Consequences

- Nothing an agent sends, pays for or deletes happens without the human seeing it first, by ref, by point or through a script.
- Agents stop mid task to wait. An agent doing many sends on one site asks once, with "Allow on this site".
- The words are English only for now. A site in another language gets no stop for its commits.
- The judgement uses names, so it misses a commit with an unusual name and holds some clicks that only open a form, such as "Reply". The lists sit in `guard/commit.rs` and are easy to tune.
- A click at a point on a canvas, or anything with no named control under it, goes ahead.
- A page's own scripts, such as an autosave, are not checked. The agent only reaches page JavaScript through `evaluate`, which asks.
- A ref click is judged by the name the agent saw, which may be stale. A live lookup, as for a click at a point, is a follow-up.
