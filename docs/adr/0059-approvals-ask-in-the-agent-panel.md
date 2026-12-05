# 0059. Approvals ask in the agent panel

- Status: proposed
- Date: 2026-12-05

Amends [0037](0037-agents-ask-before-what-cannot-be-undone.md), which said a card over the page asks. Builds on [0033](0033-agent-tabs-show-their-trail.md) and [0035](0035-agent-panel-and-marks.md).

## Context

When an agent tries something that cannot be undone, a card over the page asked the human. The agent panel beside the page only added "asked you to approve: click ..." to its steps, cut off at the panel's width. It never said why, and after an answer the steps said only "back to claude".

So the ask sat apart from the steps that led to it, and covered the page the human needs to read to decide. The steps a human reads to judge an ask are in the panel. The ask belongs there too.

## Decision

- While the agent panel shows, the ask lives in its steps, right under the "asked you to approve" line. It gives the card's message, such as "On opentable.co.uk. This can't be undone.", and the same buttons with the same answers, through `model::approval::answer`. A payment still offers only Allow and Don't allow. Nothing covers the page.
- The line it sits under is marked in `needs-you` while it waits. Its buttons are the human's, so they are ink: Allow filled with `ink`, the others on `wash`. They never take keyboard focus, so Return in the page never allows anything.
- When the panel is folded to its rail, or does not show, the card over the page asks instead, so the human is never stuck. Folding or opening the panel moves the ask between the two.
- The chrome draws both, in `tandem-ui-mac` (`mac/controller/approval/`), from the tab's control in the model. It passes the answer to the app through `ContentSource::answer_approval`, and the app passes it to the broker. The card is shown only over the active tab's page, and goes when the tab changes. The shell no longer draws its own card.
- The answer goes into the steps in the human's words: "you allowed: click "Complete booking"", "you allowed it on this site" or "you didn't allow it". It replaces "back to claude" for that change of control. The ask leaves the panel at once, though the allowed action may still be running.
- No step line is cut short. A long one wraps onto as many rows as it needs.

## Consequences

- The human reads the steps and decides in one place, and the page stays clear to check.
- The ask is gone from the page once the human answers in either place. If the broker refuses or loses the answer, the tab still shows it waits, in the sidebar and the panel's status, and taking over drops the held action as before.
- A tab in a split's other half, or in picture in picture, shows its ask only once it is the active tab.
- Wrapped lines make rows of different heights. Scrolling still moves one line at a time.
