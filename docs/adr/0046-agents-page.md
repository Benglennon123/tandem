# 0046. The agents page

- Status: proposed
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

### How it opens

- Pressing an agent group's header in the sidebar opens the page on that agent.
- "Agents" in the command bar, and Window > Agents with its own shortcut, open it on the agent that needs you, else the last one that worked.
- The address bar reads "Agents". Picking a tab, a space or a new tab leaves it, as for settings. Cmd+W, Done and Escape close it.

### Layout

The settings layout, reused: a list on the left, `settings-nav` wide, and the chosen agent on the right.

```text
Agents                         Claude                               Done
                               claude · working  ●
Needs you                      [ Pause ]  [ Stop ]
  claude · sign in             ─────────────────────────────────────────
                               Now
Claude          ●              Inbox - Gmail             mail.google.com
Codex           ●                clicked Archive                [Go to]
Gemini                           working                      [Take over]
                               Sign in - GitHub              github.com
Earlier today                    sign in                        [Go to]
  Claude, 09:12                  needs you              [Hand back...]
                               ─────────────────────────────────────────
                               Site rules
                                 none yet
                               ─────────────────────────────────────────
                               History
                               Today, 14:02 · 3 tabs · 42 steps
                                 run 1 · 6 s
                                   opened a tab
                                   went to mail.google.com/mail/u/0
                                   typed into Password
                                 run 2 · 12 s · saved as recipe archive-old
                                   ...
```

- **Needs you** heads the list when any tab waits on the human, one row per tab, its reason in `needs-you`. Pressing one opens that tab.
- **Agents** follow, connected ones first, each with its mark, its name and the dot from the sidebar. Agents gone this session sit under "Earlier today" in `ink-3`, with the time they connected.
- The chosen agent's header is the panel's: mark, name in the serif, the status line in mono.

### Live: what each agent is doing

- **Now** lists every tab the agent holds, in every window: title, host, its latest step in mono (the accent while it works), and its state in the sidebar's words.
- Each row has **Go to**, which shows the tab in its window, and the tab's action from the panel: **Take over**, or **Hand back** while the human has it or it waits.
- **Pause** pauses the agent in every tab at once. The broker refuses each call from it with `paused`, "the human paused you", until **Resume**. Tabs keep their control, so Resume puts everything back as it was. A paused agent's dot holds still in `ink-3`, and the status line says "paused".
- **Stop** ends the agent's session in tandem. The broker lets go of its tabs as when it disconnects (ADR 0040): taken tabs go back, opened tabs stay open and are marked done. Every later call on that connection fails with `stopped`, "the human stopped you". Stop asks once, in a line under the buttons: "Stop Claude? Its tabs stay open." with Stop in `danger` and Cancel.
- Pause, Resume and Stop are the human's actions, so they stay in ink. Only agent activity is in the accent.

### Handing a tab back and forth

The handoff stays as it is. The page adds one thing: a short note from the human.

- **Hand back...** opens one field under the row: "Note for Claude (optional)", then Hand back. The panel's Hand back does the same when Option is held, and plain Hand back stays one click.
- The broker keeps the note on the tab and gives it to the agent once, as `note` on its next result in that tab, and in `listTabs`. That field already exists for approvals (ADR 0037), so the agent API gains no field and no words. A note is at most 280 characters and is never in the trail, the log or telemetry.
- The agent's reason from `requestHuman` shows in Needs you, in the row and in the history, as today.
- Agents that wait for the human keep polling `listTabs` or retrying, as today. A blocking `requestHuman` is a follow-up that changes the agent API and needs `just bench-gap`.

### History

- History is a timeline per agent. A **task** is one connection, from connect to disconnect or Stop: agents name no tasks, and a connection is the honest unit. Within a task, a **run** is one `execute` call, with how long it took and whether it threw.
- Each line is a trail entry, worded by the same `words` as the panel: tabs opened and taken, pages landed on, clicks, typing, form sends, scripts, control changes, approvals. So the secret rules of ADR 0033 hold as they are: typed text shows only when the broker is sure the field is not secret, `fillForm` names fields and never values, and a single key reads "pressed a key".
- Pressing a line goes to that tab, opens its panel and scrolls its steps to that step, with the step lit. If the tab is gone, the line says "tab closed" in `ink-3` and does nothing.
- History is kept in memory for the life of the app, at most 2,000 entries per agent and 20 tasks per agent, the oldest dropped first and counted. It survives the tab closing and a taken tab going back. It goes on quit. It is never written to disk, never in telemetry and never readable by an agent. Agent tabs are not restored (ADR 0007), so their history is not either.
- Frames stay on their tab (ADR 0034). The page links to the replay of a tab that still has one. It keeps no pictures of its own.

### Recipes

- When a run is saved with `save_recipe`, its run line says "saved as recipe archive-old", and "waiting for you" until the human approves it.
- A `run_recipe` call is a run of its own, headed "ran recipe archive-old", or "recipe archive-old stopped at Archive" when it stopped.
- Pressing the recipe name shows its site, description, inputs and approval in a small sheet, read from `tandem-recipes`. Approve and Delete wait for the recipes pane in settings, which this page will link to once it exists.

### Site rules

A separate change adds per-site rules for agents. The page leaves them a section between Now and History, headed "Site rules", listing the sites the agent's tabs are on. Until that change lands, the section says "none yet" in `ink-3`. The model has a `SiteRules` slot with no rules in it, so the other change fills rows and draws nothing new.

### Where things live

- `tandem-core::agents` holds `AgentEvent`, plain data: connected (with its client name), gone, paused, resumed, stopped, run started, run ended, recipe saved, recipe ran.
- `tandem-broker::agents` keeps the connected agents: name, connect time, paused, stopped, and the run in progress. It refuses calls from a paused or stopped agent in `authorize` and in `open_tab`, and sends each change to an `AgentHook`, as control changes go to the `ControlHook`. The hand-back note lives on `TabEntry`. `BrokerError` gains `Paused`-for-agent and `Stopped`.
- `tandem-mcp` tells the broker when a connection starts and ends and when an `execute` or `run_recipe` call starts and ends. It keeps nothing.
- The shell posts each `AgentEvent` to the UI thread, where one `AgentCenter` per process collects it with the steps and control changes it already posts to the windows.
- `tandem-ui-mac::model::agent_center` is that `AgentCenter`: agents, tasks, runs and lines, the caps, Needs you, and what a press on a line does. Plain data with unit tests.
- `mac/controller/agent_center/` draws the page, on the cover host that settings use, with one file for the list, the agent, the history and the note field.

### Privacy

- Nothing on the page leaves the Mac. No new telemetry event carries a URL, title, step, reason or note. Opening the page counts under `command_used` as `agents_page`, and Pause and Stop under `control_changed` with `to` set to `paused` or `stopped`. `docs/telemetry.md` gains those values and the two new error codes.
- The page shows only what the trail already shows, so it hides what the trail hides.

## Consequences

- One place shows every agent, every tab it holds, and what it did, without visiting each tab.
- The human can stop a runaway agent in one press, across every tab it holds.
- A note goes back to the agent without changing the agent API, so `just bench-size` should not move. It is still run, as the result of a call changes.
- History costs memory: about 200 bytes a line, so at most about 400 KB per agent.
- A task is a connection. An agent that keeps one connection for a whole day shows one long task, split only into runs. Agents that name their tasks would need an API change.
- Pausing only refuses calls. A call already running finishes its current action first.
- Lines for tabs that are gone cannot be opened, and their replay is gone with them.
