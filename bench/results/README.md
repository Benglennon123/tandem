# Cost per task: what the kept runs show

Is tandem cheaper per task than other browser tools? On the runs we have kept, mostly no. But the four-tool and full-suite runs measured tandem before code mode became the only way in ([ADR 0031](../../docs/adr/0031-code-mode-is-the-only-way-in.md)), when agents saw 24 tools. No kept run measures today's tandem on more than four tasks. Treat this page as a starting point, not a result.

Every chart here is made from a results file in `bench/baselines/` by `plot.py`. Run `uv run bench/results/plot.py` to make them again.

## The short answer

- Across four tools on the 22 harder tasks, tandem was third cheapest by median cost per task. browser-use was cheapest.
- tandem was the cheapest tool, or even with it, on 6 of those 22 tasks. On the other 16, another tool was cheaper, by up to 131%.
- Against Playwright MCP alone, on every local task, tandem was cheaper on 38 of 54 tasks and had the lower median. It still cost more in total, because a few tasks cost it far more.
- The latest gap check, on Sonnet, has tandem cheaper than browser-use on 3 of 4 tasks. Those are the four tasks where tandem used to cost most, and tandem was tuned against them, so they are not a fair sample.

## Median cost per task, four tools

![Median cost per task by tool](median-cost-four-tools.png)

Opus 5.5, one run per task, build `a9cf910`. Every tool passed all 22 tasks, so cost is the only thing that separates them here. Playwright MCP and browser-use were cheaper than tandem, and Chrome DevTools MCP was about even with it.

## Where tandem wins and loses

![tandem's cost against the cheapest other tool, per task](per-task-vs-cheapest.png)

The same run, task by task, against whichever tool was cheapest on that task. tandem does best on form-filling and multi-tab flows. It costs most on `ui-random-ids`, `chore-bulk`, `spa-virtual` and `chore-count`: big lists, many pages and lookalike buttons. Those are the tasks the gap check now tracks.

## tandem against Playwright MCP, every local task

![tandem against Playwright MCP](full-suite-vs-playwright.png)

Opus 5.5, one run per task, build `c5c8782`, 54 tasks. Points below the line are tasks where tandem was cheaper. Most sit close to the line. A few outliers, led by `chore-bulk`, cost tandem much more, which is why its total is higher while its median is lower.

## The latest gap check

![Gap check: tandem against browser-use](gap-check-vs-browser-use.png)

Sonnet 5.5, one run each. tandem was cheaper on `ui-random-ids`, `chore-bulk` and `form-combobox`, and dearer on `spa-virtual`. This is the most recent tandem build in the data, so it is the best sign that tandem has improved. It cannot be set against the Opus charts above: the model differs, and these four tasks were picked because tandem was weakest on them.

## How far to trust this

- One run per task everywhere. Gaps of a few percent are within run-to-run noise.
- The four-tool and full-suite runs are from tandem builds about 150 commits old, before code mode was the only way in. Their tandem had 24 tools. Around 58 of the commits since changed the agent tools. The current build has not been measured on these tasks.
- Code mode cut tokens far more than cost. ADR 0031 measured 57% fewer median tokens but a 12% lower median cost, because the tokens it removed were tool definitions, which after the first turn are cheap cache reads.
- In the gap check, about three quarters of each run's cost, for tandem and browser-use alike, is cache writes: everything new entering the context, which is tool results and the model's own scripts. Cutting what tools return and how much the model writes is what moves cost.
- Opus and Sonnet runs never compare with each other.
- The tasks were written by the tandem team, and tandem's tools were tuned on some of them. Only the holdout tier is clean of that, and it has no recorded run yet.
- No hard-tier or holdout baseline exists yet. Those tiers are the ones built to tell the tools apart.

## What would settle it

One run of the 22 harder tasks, plus the hard and holdout tiers, on the current build, across all four tools, on Sonnet 5.5. Then the same with `--runs 3` before anything is published, so each figure has a spread. Keep the results in `bench/baselines/` and run `plot.py` again.
