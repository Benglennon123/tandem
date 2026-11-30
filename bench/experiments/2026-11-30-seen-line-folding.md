# Fold snapshot lines the agent already read

Tried 2026-11-30. Not merged.

## Idea

Agents return a whole-page snapshot on nearly every `execute` turn. The banners, menus, forms and tables they read a turn ago get written to the prompt cache again, and cache writes are most of a run's dollars. So the server would remember which snapshot lines it already sent each agent, per tab, and fold each run of three or more such lines in a later answer into one marker, `- … N lines as before`. Scripts still get every node, so `find` and `locate` work as before. Only the text that goes back to the model changes, so there is no new reason to split a task into more calls.

How refs stay good: a line with the same ref always folds. A line whose ref changed, as after a reload, folds only when its old ref still works. That means it is the only node with its role and name, which is where the engine already moves a gone ref, or it is a container such as a banner or a form that nobody acts on.

## Branch

`t3/agent-seen-dedup`, commit `cceda9e`. The folding and each agent's shown lines are in `crates/tandem-broker/src/shown.rs`. `crates/tandem-mcp/src/code/shown.rs` records which tab each line came from during a run and folds the answer. Both have unit tests. The first commit, `ca0b187`, also has the escape hatch described below.

## Conditions

- Claude Sonnet 5.5, the tandem harness only, one run per task.
- Tasks: work-list, nav-compare, flow-settings-save, read-thread, ui-sheet and spa-triage.
- Version 1, with an escape hatch: `20261130T221909Z.json`, in the main checkout's `target/agentbench/`. The seeded runner wrote it there, but the run launched the branch's build.
- Version 2, without one: `20261130T222458Z.json`, in the branch's worktree.
- Compared with `bench/baselines/20261130T213001Z.json`.
- Without the model: replayed on the streams of `20261130T220548Z`, the fold removed 19% of tool-result bytes, 54% on flow-settings-save and none on read-thread or ui-sheet. A probe that replays flow-settings-save and work-list over nine `execute` calls went from 25.3 KB to 10.3 KB. `just bench-size` stayed within budget.

## Result

All tasks passed in both versions.

| Task | Before | Version 1 | Version 2 |
|---|---|---|---|
| flow-settings-save | 9 turns, $0.0691 | 9 turns, $0.0814 | 9 turns, $0.0639 |
| nav-compare | 7 turns, $0.0857 | 7 turns, $0.0722 | 8 turns, $0.0833 |
| read-thread | 4 turns, $0.0582 | 5 turns, $0.0667 | 3 turns, $0.0504 |
| spa-triage | 12 turns, $0.1514 | 20 turns, $0.2562 | 18 turns, $0.2047 |
| ui-sheet | 6 turns, $0.0612 | 5 turns, $0.0529 | 8 turns, $0.0716 |
| work-list | 10 turns, $0.0938 | 10 turns, $0.0912 | 10 turns, $0.0873 |
| All six | 48 turns, $0.519 | 56 turns, $0.621 | 56 turns, $0.561 |
| Without spa-triage | 36 turns, $0.368 | 36 turns, $0.364 | 38 turns, $0.357 |

## Why it didn't win

- In version 1 the first marker said `snapshot(tab, { all: true })` shows every line. From then on the agent added `all: true` to nearly every snapshot: 6 of 8 calls on flow-settings-save. That undid the fold. Version 2 had no way to ask, since the folded lines are already in the model's context.
- "As before" doesn't tell the agent where it is now. On spa-triage the agent snapshotted to see the page after going back to the inbox and got `- … 18 lines as before`. It moved to `evaluate` reads and polling loops, at 18 to 20 turns against 10 to 12.
- The saving is small at best. Content the model has seen before is about 5 to 15% of a task's dollars. Most of the cost is new content and the scripts the model writes. Version 2 cut tool-result tokens by 32% on flow-settings-save but by 9% at most on the rest, and one extra turn costs more than that saves.

## Caveats

- One run per version per task, so a turn or two either way is noise. spa-triage is the exception: 20 and 18 turns in our two runs, against 12 in the baseline and 12 and 10 in two runs another thread made on main the same evening.
- Only Sonnet was measured.
- The spa-triage agent turned to `evaluate` at its second call, before any marker could show, and the baseline did too. The markers may have made that path longer rather than started it.

## Try again if

- A folded answer also says where the agent is: URL, title and what changed since the last answer. Then "as before" does not leave it unsure of the page.
- The fold is limited to content that cannot answer "where am I", such as a banner, a navigation menu, or a table header that stays put.
- There is never an opt-out the model can reach for by default.
