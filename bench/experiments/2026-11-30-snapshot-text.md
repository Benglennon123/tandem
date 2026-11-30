# Short text in the default snapshot, then one snapshot view

Tried 2026-11-30 in two rounds. Not merged.

## Idea

In the rerun streams (`20261130T220548Z`), 28 of 36 `snapshot` calls asked for `mode: "full"`, often right after an action whose result already said what changed. The default view dropped plain text agents need, such as "Page 1 of 1, 0 records" on work-list. Prices, counts, errors and status lines were the usual losses.

1. Round one kept short standalone text, up to 120 characters, in the default view. It still left out banners, navigation, footers, prose and text a control's name already says. `api.d.ts` said the default holds this text.
2. Round two removed the choice. Code mode's `snapshot` took no `mode` and ignored `{mode: "full"}` quietly. A `query` read the full page whenever that found more matches.

## Branch

`t3/agent-snapshot-text`. Round one is commits `16fab59` and `f88ec49`, round two is `75ac47d`. Unit tests cover the new view in the engine's snapshot modules.

## Conditions

- Claude Sonnet 5.5, the tandem harness only, one run per task.
- Tasks: work-list, nav-compare, flow-settings-save, read-thread, ui-sheet and form-wizard.
- Before: `20261130T220548Z.json`, on main. Round one: `20261130T222422Z.json`. Round two: `20261130T223222Z.json`. Both rounds ran before #180.

## Result

All tasks passed every time.

| | Turns | Dollars | Result bytes | Full-mode snapshots |
|---|---|---|---|---|
| Before | 44 | $0.387 | 73.2k | 28 of 36 |
| Round one | 45 | $0.414 | 74.2k | 24 of 29 |
| Round two | 40 | $0.397 | 69.3k | none possible |

In round two, read-thread got cheaper through `query` ($0.048 to $0.037), and nav-compare got dearer ($0.081 to $0.090).

## Why it didn't win

- Agents choose full mode by habit. On flow-settings-save the agent asked for it in its first call, before it had seen the default. Better default content and wording don't reach that choice.
- Full mode is cheap on these fixture pages. It adds only a few lines over the default.
- With full mode gone, the agent returned `evaluate("document.body.innerText")` beside every snapshot on nav-compare, so each page came back twice. Agents want the whole page in one read.

## Caveats

Single runs vary by about 25% per task. The differences in both rounds are within that noise.

## Try again if

There is a whole-page read the agent trusts that is smaller than both full mode and `innerText`, such as text in reading order with refs only on controls. Measure it with more than one run per task.
