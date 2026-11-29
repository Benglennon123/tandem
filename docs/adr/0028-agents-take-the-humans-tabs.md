# 0028. Agents take the human's tabs

- Status: proposed
- Date: 2026-11-29

Builds on [0027](0027-agent-actions-and-snapshots-on-chromium.md).

## Context

An agent could only work in tabs it opened. The human often wants help with a page they already have open, signed in and scrolled to the right place. Opening it again in an agent tab loses that state.

The chrome also kept its own copy of who controls each tab. Changes the human made reached the broker, but changes from the agent or a page prompt did not reach the chrome. After `request_human`, the pill still said the agent was working.

## Decision

- The broker's record of control is the only one. Every change goes to a `ControlHook`, and the shell shows it in the chrome.
- `list_human_tabs` lists the human's tabs in normal windows that no agent holds. `take_tab` gives one to the agent, and `release_tab` gives it back. Private windows are never listed or taken.
- A taken tab keeps its place in the sidebar and in the saved session. It shows the pill like an agent tab, and the human's click takes it over as usual.
- A taken tab is never closed by the agent. `close_tab` is refused. Releasing it, or the agent disconnecting, gives it back still open.
- On release, the page no longer names the agent, and everything the agent turned on in the page is turned off.
- Agent tabs and the human's tabs share one Chromium request context, so they share logins. `tandem-session` is not used by CEF tabs.

## Consequences

- An agent can help in the tab the human is looking at, signed in, without asking them to sign in again.
- Any connected agent can read the URL and title of the human's open tabs. A settings switch to turn this off is a follow-up.
- Taking a tab needs no confirmation from the human. The pill shows it at once, and one click takes it back.
- Code that asks whether a tab belongs to an agent now has two meanings: opened by an agent (`Tab::in_agent_group`), or held by one (`agent.is_some()`). Placement uses the first.
