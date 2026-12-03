# 0050. The agents page

- Status: accepted
- Date: 2026-12-02

Builds on [0028](0028-agents-take-the-humans-tabs.md), [0033](0033-agent-tabs-show-their-trail.md), [0034](0034-agent-tabs-keep-a-replay.md), [0035](0035-agent-panel-and-marks.md), [0037](0037-agents-ask-before-what-cannot-be-undone.md) and [0040](0040-agent-tabs-stay-open-when-the-agent-is-done.md). Opens like settings, see [0020](0020-settings-open-in-the-page.md).

## Context

Everything tandem shows about agents is per tab. The sidebar groups agent tabs by agent and sums each group up as "working", "needs you" or "you have it". The agent panel shows one tab's steps and replay. To learn what three agents are doing across nine tabs, the human visits nine tabs.

What exists today:

- **Handoff.** `tandem.requestHuman(reason)` pauses a tab with a reason. The human hands it back from the panel. The agent can take it back itself with `tandem.handBack()`. Clicking into a tab takes it over. A commit stops for approval (ADR 0037). A page prompt pauses the agent (ADR 0008). All of it goes through `Control` in the broker and its `ControlHook`.
- **History.** Each agent tab keeps its trail, the last 200 steps worded for the human with secrets hidden, and its replay frames. Both live on the tab in the chrome. A taken tab loses both when it goes back to the human, and both go when the tab closes.
- **Agents.** The broker knows each agent's id and name. It does not keep when the agent connected, whether it is still connected, or which call it is running. The MCP server knows the client name when the agent connects.
- **Recipes.** `save_recipe` and `run_recipe` reach the broker's recipe store, but nothing tells the chrome. There is no recipes pane yet. Approval goes through `tandem-mcp recipes approve`.

What is missing: one place for every agent, a way to pause or stop a whole agent, history that outlives a tab, a note from the human when handing back, and a link from a run to the recipe it became.

## Decision

An agents page, on the page sheet where a web page would be, like settings. It is the chrome's view of what the broker enforces. It holds no policy.

v1 is the live view, Pause and Resume, Stop, history on disk, and a slot for site rules. A note on hand back and links to recipes are follow-ups, listed at the end.

### How it opens

- "Agents" in the command bar, View > Agents, Cmd+Shift+A and the agents button after the bin in the sidebar's bottom bar open it on the agent that needs you, else the last one that worked.
- The address bar reads "Agents". Picking a tab, a space or a new tab leaves it, as for settings. Cmd+W, Done and Escape close it.

### Layout

The settings layout, reused: a list on the left, `settings-nav` wide, and the chosen agent on the right.

```text
Agents            claude                                          Done
                  ● claude · needs you
Needs you         Pause   Stop
claude · sign in
                  Now
Agents            Amazon.com            amazon.com      Go to  Take over
claude     ●      clicked Schwinn Twinn Classic
codex      ●      Sign in               accounts...     Go to  Hand back
                  sign in to continue
Earlier
claude, 09:12     Site rules
                  None yet

                  History
                  Today at 14:02 · 5 steps
                  claude opened this tab
                  run 1 · 7 s
                    went to www.amazon.com
                    typed into Password
                  run 2 · running
                    clicked Schwinn Twinn Classic
```

- **Site rules** heads the list, always. Picking it shows the human's rules for agents on each site, and the form that adds and edits them (ADR 0051). It used to be a Settings pane.
- **Needs you** follows when any tab waits on the human, one row per tab, its reason in `needs-you`. Pressing one shows that tab.
- **Agents** follow, connected ones first, each with its name and the dot from the sidebar. **Earlier** lists past tasks from disk, with the agent and when it began.
- The chosen agent's head is its mark and its name as the agent panel shows them, then the status line in mono with its dot. Under it, its figures: tabs, steps, runs and time, with Pause and Stop at their right.
- Each tab is a card. The history is a timeline, as in the agent panel, with times down the left and each run under its own tag.

### Live: what each agent is doing

- **Now** lists every tab the agent holds: title, host, and its latest step in mono, in the accent while it works, or its state in the sidebar's words.
- Each row has **Go to**, which shows the tab in its window, and the tab's action from the panel: **Take over**, or **Hand back** while the human has it or it waits.
- **Pause** pauses the agent in every tab at once. The broker refuses each call from it with `agent_paused`, "the human paused you", until **Resume**. Tabs keep their control, so Resume puts everything back as it was. A paused agent's dot holds still in `ink-3`, and the status line says "paused".
- **Stop** ends the agent's session in tandem. The broker lets go of its tabs as when it disconnects (ADR 0040): taken tabs go back, opened tabs stay open and are marked done. Every later call on that connection fails with `stopped`. Stop asks once, in a line under the buttons: "Stop claude? Its tabs stay open." with Stop in `danger` and Cancel.
- Pause, Resume and Stop are the human's actions, so they stay in ink. Only agent activity is in the accent.

### Handing a tab back and forth

The handoff stays as it is: `tandem.requestHuman(reason)`, Take over and Hand back, approvals and page prompts, all through `Control` in the broker. The page shows each waiting tab in Needs you with its reason and offers the same Take over and Hand back as the panel.

### History

- A **task** is one connection, from connect to disconnect or Stop. Agents name no tasks, and a connection is the honest unit. Within a task, a **run** is one `execute` or `run_recipe` call, with how long it took and whether it threw. Run 0 holds what happened between calls.
- Each line is a trail entry, worded by the same `words` as the panel: tabs opened and taken, pages landed on, clicks, typing, form sends, control changes, approvals. So the secret rules of ADR 0033 hold as they are: typed text shows only when the broker is sure the field is not secret, `fillForm` names fields and never values, and a single key reads "pressed a key".
- Pressing a line in a tab still open shows that tab. It does not scroll the panel to the step.
- History is kept on disk, in `history.sqlite` in the profile, as tables `agent_tasks` and `agent_lines`. A task keeps at most 2,000 lines. Tasks older than 30 days are forgotten at launch. The page lists the last 50 and reads a task's lines when it is picked.
- Settings > Privacy > "Keep agent history" turns it off. Turning it off forgets every task at once. History is never in telemetry and never readable by an agent.
- Frames stay on their tab (ADR 0034). The page keeps no pictures of its own.

### Site rules

A separate change adds per-site rules for agents. The page leaves them a section between Now and History, headed "Site rules". Until that change lands, it says "None yet" in `ink-3`. `model::agent_center::SiteRule` is the slot: the page takes a list of them for the chosen agent, so the other change fills rows and draws nothing new.

### Where things live

- `tandem-core::agents` holds `AgentEvent` and `AgentNews`, plain data: connected, holds a tab, let go of a tab, call started, call ended, paused, resumed, stopped, gone.
- `tandem-broker::agents` keeps which agents are paused or stopped. It refuses their calls in `authorize`, `open_tab` and `take_tab`, and sends each change to an `AgentHook`, as control changes go to the `ControlHook`. `BrokerError` gains `AgentPaused` and `Stopped`.
- `tandem-mcp` tells the broker when a connection starts and when an `execute` or `run_recipe` call starts and ends. It keeps nothing.
- The shell posts each `AgentNews` to the UI thread, where one `AgentCenter` per process collects it with the steps and control changes it already posts to the windows, and writes lines through the `HistoryWriter` thread.
- `tandem-ui-mac::model::agent_center` is that `AgentCenter`: agents, tabs, runs and lines, the caps, Needs you, and the rows the page draws. Plain data with unit tests.
- `mac/controller/agent_center/` draws the page, on the cover host that settings use, with one file each for the page, the list and the body.

### Privacy

- Nothing on the page leaves the Mac. No telemetry event is added. Opening the page counts under `command_used` as `open_agents`. The privacy switch counts under `setting_changed` as `agents`. The two new error codes are in `docs/telemetry.md`.
- The page shows only what the trail already shows, so it hides what the trail hides.

### Follow-ups

- A short note from the human on hand back, given to the agent once on its next result in that tab.
- Recipe links: "saved as recipe" on a run line, and a `run_recipe` run headed with its recipe.
- Pressing an agent group's header in the sidebar to open the page on that agent.
- Pressing a history line to scroll the panel to that step.
- A blocking `requestHuman`, which changes the agent API and needs `just bench-gap`.

## Consequences

- One place shows every agent, every tab it holds, and what it did, without visiting each tab.
- The human can stop a runaway agent in one press, across every tab it holds.
- The agent API gains two error codes and no fields, so `just bench-size` does not move.
- History costs disk: about 200 bytes a line, so at most about 400 KB a task, and 30 days of tasks.
- A task is a connection. An agent that keeps one connection for a whole day shows one long task, split only into runs. Agents that name their tasks would need an API change.
- Pausing only refuses calls. A call already running finishes its current action first.
- Lines for tabs that are gone cannot be opened, and their replay is gone with them.
