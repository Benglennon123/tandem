# Who controls a tab

Control states, handing a tab to the human and back, taking the human's tabs, and the agents page. Start with the [overview](../architecture.md).

## Control states

Each tab has one owner agent and one control state, `tandem_core::Control`.

```mermaid
stateDiagram-v2
    direction LR
    Agent --> AwaitingHuman: agent calls requestHuman
    Agent --> AwaitingApproval: action that cannot be undone
    Agent --> Human: human clicks or types in the tab
    AwaitingHuman --> Human: human acts
    AwaitingApproval --> Agent: human answers, allow or deny
    AwaitingApproval --> Human: human takes over
    Human --> Agent: human hands back, or agent calls handBack
    Human --> Kept: human keeps control
    Agent --> Kept: human keeps control
    Kept --> Human: human lets the agent take it back
    Kept --> Agent: human hands back
```

The agent may act only in `Agent`. In any other state the broker returns `Paused`. Approvals are in [how agents drive tandem](agents.md#approvals).

The human hands back through the shell. The agent can also call `tandem.handBack` to take its tab back, by default even after the human took over, for example when the human solved a CAPTCHA and forgot to hand back. The human has two hard blocks. "Keep control" in the sidebar's tab menu sets the tab to `Kept`, and only the human hands a kept tab back. Pause or Stop on the agents page refuses every call of that agent, `handBack` too.

## Handoff flow

1. The agent hits a CAPTCHA or 2FA and calls `tandem.requestHuman`.
2. The broker sets the tab to `AwaitingHuman` and logs the request.
3. The shell shows the tab and the reason to the human.
4. The human solves it. Cookies land in the profile's Chromium cookie store, which agent tabs and the human's tabs share.
5. The human hands back. The broker sets the tab to `Agent`.
6. The agent's next call succeeds and it carries on.

## Takeover flow

1. The human clicks or types in an agent's visible tab.
2. The chrome sees it through an app-local `NSEvent` monitor. A mouse-down counts if the topmost view under the pointer is inside the tab's page. A key-down counts if the page has keyboard focus and Command is not held. Scrolling does not count.
3. The chrome sets the tab to `Human` in its model, so the sidebar and pill update, and tells the shell through `ContentSource::control_changed`.
4. The shell reports it to the broker with `human_takeover`.
5. The broker sets the tab to `Human`. Agent calls return `Paused`. The agent's own `handBack` takes the tab back, unless the human paused or stopped the agent.
6. The human hands back from the pill. The shell calls the broker's `hand_back`.

Agent input never counts as a takeover. CEF sends injected input straight to the renderer, so it never passes through `NSApplication` and the monitor never sees it.

Agent tabs in the chrome use the broker's `TabId`, so takeover and hand back reach the right tab. A chrome tab the broker does not know answers `UnknownTab`, and the change stays local.

The broker's record of control is the only one. Every change, from the agent (`requestHuman`, its own `handBack`), the human, or a page prompt, goes to the broker's `ControlHook`. The shell posts it to the chrome's `set_agent_control`, so the pill always shows what the broker enforces.

## Taking the human's tabs

An agent may work in a tab the human already has open.

1. `tandem.listHumanTabs()` lists the tabs in normal windows that no agent holds, with `active` on the shown one. Private windows are never listed.
2. `takeTab` makes the tab the agent's under its own ID. The chrome marks it taken (`AgentTab::taken`): it keeps its place in the sidebar and in the saved session, and shows the pill like any agent tab. The engine wraps its browser with `AgentPage::new`, as for a tab the agent opened.
3. The usual rules apply. Only that agent may act. The human's click or key takes it over. `closeTab` is refused with `humans_tab`.
4. `releaseTab`, or the agent disconnecting, gives it back. `AgentPage` clears the page's agent owner, turns off what it turned on (focus emulation, drag interception, the DevTools domains) and removes its DevTools observer. The chrome removes the agent and leaves the tab open.

## When the agent is done

When an agent disconnects or finishes, `Broker::agent_gone` lets go of every tab it held. None of them closes.

1. A taken tab goes back to the human, as above.
2. A tab the agent opened stays open. `AgentPage` releases it the same way. The shell posts `agent_done` to the chrome, which sets `AgentTab::done`: control goes to the human, the trail ends with "claude is done", and the trail and replay stay.
3. The sidebar says "claude · done" in `ink-3` with no dot. The agent panel says "Done" and has no action, open or folded. Its steps and replay stay.
4. A popup the agent drove closes.
5. Only `closeTab` closes an agent's tab.

### Taking up a tab again

Each connection is a new agent, so an agent that reconnects starts with an empty `listTabs()`. It may take up the tab it left, instead of opening another.

1. `listHumanTabs()` also lists the tabs an agent opened and left, marked `left: true`. Only an agent of the same name, as its client introduced itself, sees or takes them. The name is what the client says, so another session of the same app sees them too.
2. While an agent has no tab at the start of an `execute` run and there are such tabs, the result says how many in `left_tabs`. Nothing is taken unasked.
3. `takeTab` works as for any tab of the human's: the click takes it over, password fields are cleared first, and `closeTab` is refused. The tab stays in the agent group with its trail, and is done again when the agent lets go.
4. The tab is not offered if the human had it when the agent left, or has clicked, typed or gone somewhere in it since (`AgentTab::yours`). Nor if the human stopped the agent. The broker keeps this in memory only.

## Agents page

One page for every agent, on the sheet like settings.

- The broker keeps which agents are paused or stopped (`tandem-broker::agents`) and refuses their calls in `authorize`, `open_tab` and `take_tab`. It sends each agent's news, such as connected, holds a tab, call started, paused or gone, to an `AgentHook`.
- `tandem-mcp` refuses a paused or stopped agent's call before it runs, and reports when an `execute` or `run_recipe` call starts and ends.
- The shell posts news, trail steps and control changes to one `model::agent_center::AgentCenter` on the UI thread (`apps/tandem-shell/src/agent_center.rs`). It writes each line to `history.sqlite` through the `HistoryWriter`, while Settings > Agents > "Keep agent history" is on.
- `mac/controller/agent_center/` draws the page on the cover host. Pause, Resume and Stop go back to the broker through the shell's control reporter.
