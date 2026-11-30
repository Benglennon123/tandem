# Action diffs on every action

Tried 2026-11-29. The full version was not merged. A leaner version later shipped in `2971d8d`, "Leaner action diffs and visible button text for agents".

This entry was written on 2026-11-30 from notes kept at the time. The results files are no longer at hand, so the numbers below are as noted then.

## Idea

Make every action return a diff of the page: steady refs, full mode, moves, popup pages, a `batch` op, and `open_tab` with a url. The agent would then need fewer snapshots.

## Branch

`t3/agent-action-diffs`. It was never pushed and lives only in the main checkout.

## Conditions

- The tandem harness, 3 runs per task. The notes don't name the model. Agentbench moved from Opus 5.5 to Sonnet 5.5 that same day, so these numbers may not compare with later Sonnet runs.
- 12 tasks the change touched, compared with main.

## Result

- Median turns went from 4 to 5, and median tokens from 62k to 79k.
- It won on spa-virtual, 7 turns down to 3. It lost on nav-back, flow-multitab, ui-popup and auth-session.
- A narrower retry, with the tool descriptions restored, also lost. It passed 33 of 36, with median 5 turns against 4, though tokens fell to 60k.

## Why it didn't win

With a useful answer from every action, the agent stopped bundling steps into one `execute` run and made one tool call per step. Each call is a turn, and a turn costs about 12k tokens of fixed context, so the extra calls cost more than the saved snapshots. A diff in interactive mode also hid status text, which forced extra snapshots.

## Caveats

- Turns and tokens were the measure. Dollars were not compared directly.

## Try again if

- A turn's fixed context gets much cheaper, so more and smaller calls stop costing more.
- Agents keep bundling steps in `execute` even when single actions answer well.
