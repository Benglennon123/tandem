# 0040. Agent tabs stay open when the agent is done

- Status: proposed
- Date: 2026-11-30

Builds on [0028](0028-agents-take-the-humans-tabs.md), [0033](0033-agent-tabs-show-their-trail.md), [0034](0034-agent-tabs-keep-a-replay.md) and [0035](0035-agent-panel-and-marks.md).

## Context

When an agent finishes, the human wants to look at what it left: the page it ended on, its trail and its replay. A tab an agent took from the human already goes back to them, still open. A tab the agent opened did not.

The engine closed a tab whenever the broker dropped its page. `closeTab` worked that way, and so would anything else that let go of a page. When the agent disconnected, the broker kept the tabs it had opened under the gone agent. They stayed open, but no agent could reach them, and the sidebar still said "working".

## Decision

- Dropping a page never closes its tab. It hands the tab to the human. For a taken tab that is the give back from ADR 0028. For a tab the agent opened, the tab stays where it is and is marked done.
- Closing is explicit. `EngineBackend::close_page` closes the tab of a page the agent opened. The broker calls it from `close_tab`, before it drops the page, and only there. `tandem.closeTab` still works, and is still refused for a taken tab.
- `Broker::agent_gone` lets go of every tab the agent held: taken, opened, held by the human or waiting on them. The agent can no longer reach any of them. A popup it drove still closes with it, as popups are the agent's own windows.
- On drop, the engine releases a tab's DevTools the same way for both kinds: the page names no agent, and what the agent turned on is turned off.
- The chrome marks the tab done (`AgentTab::done`). It stays in the agent group, keeps its trail and replay, and is the human's: its control is `Human`, with no "you took over" line. The trail ends with "claude is done".
- A done tab reads as finished, not as yours or working. The sidebar line says "claude · done" in `ink-3`, with no dot. The page has no outline. The agent panel says "Done" in `ink-3`, with no dot, keeps its steps and replay, and has no action, open or folded, as there is no one to hand back to.
- The code mode declaration is unchanged. The tool description is at Claude Code's 4,096 character limit, so it gains no line telling agents to leave tabs open. An agent that calls `closeTab` on its own still closes the tab.

## Consequences

- The human can look through what an agent did after it is gone, without asking it.
- Agent tabs pile up in the agent group until the human closes them. They are not restored on relaunch (ADR 0007), so they never outlive the session.
- A done tab keeps up to 24 MB of replay frames until it closes (ADR 0034).
- A done tab is not offered to agents in `listHumanTabs`, as it still sits in the agent group. A later change may let an agent take it.
- A taken tab still loses its trail and replay when it goes back to the human, as ADR 0033 and 0034 say. Keeping them is a follow-up.
- An engine that cannot close tabs answers `closeTab` with `unsupported`, instead of closing nothing quietly.
