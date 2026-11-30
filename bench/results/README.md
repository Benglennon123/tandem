# Cost per task: what the kept runs show

Is tandem cheaper per task than other browser tools? On this run, yes. Across 34 tasks, tandem's median cost per task was $0.035. The cheapest other tool, Playwright MCP, came to $0.044. tandem passed all 34. So did browser-use and Playwright MCP.

That is one run per task, on Sonnet 5.5, on tasks the tandem team wrote. Read the limits below before you quote it.

The run is [`20261130T213001Z`](../baselines/20261130T213001Z.md), recorded on 30 November 2026 at build `d3bf05b`. It is the first baseline of tandem with code mode as the only way in ([ADR 0031](../../docs/adr/0031-code-mode-is-the-only-way-in.md)). Runs kept before it measured tandem before code mode, so they were removed.

Every chart here is made from a results file in `bench/baselines/` by `plot.py`. Run `uv run bench/results/plot.py` to make them again.

## Headline

| Tool | Passed | Median cost per task | Total for 34 tasks | Median wall time |
|---|---|---|---|---|
| tandem | 34/34 | $0.035 | $1.58 | 12.4 s |
| browser-use | 34/34 | $0.046 | $1.79 | 12.7 s |
| Playwright MCP | 34/34 | $0.044 | $2.02 | 15.9 s |
| Chrome DevTools MCP | 32/34 | $0.051 | $2.02, plus 2 runs with no cost recorded | 15.8 s |

![Median cost per task by tool](median-cost-by-tool.png)

Medians take the lower middle, as the runner's report does. The tasks are the 22 harder tasks, the 6 of the hard tier and the 6 of the holdout tier. See [methodology](../docs/methodology.md) for each.

## Per task

![tandem against the cheapest other tool, per task](per-task-vs-cheapest.png)

Each row sets tandem's cost against the cheapest other tool that passed the task. tandem was cheaper on 23 of 34 tasks. On the median task it cost 12% less than the cheapest other tool.

Where it wins most:

- Pages that fight the agent: `ui-distractor`, `ui-random-ids` and `ui-cookie-banner`, 26% to 33% cheaper.
- Forms with dependent fields: `work-form`, 35% cheaper than browser-use, and less than a third of Chrome DevTools MCP's cost.
- Long signed-in jobs: `work-admin-session`, 20% cheaper, and `work-reconcile`, 15% cheaper.

Where it loses:

- 11 tasks cost more on tandem. Six of them by 10% or more, five of them listed below.
- `chore-count`, `ui-kanban-limit` and `spa-triage` are within 4%. That is noise for one run.

## The five tasks where tandem is furthest behind

Each is set against the cheapest other tool on that task. The figures come from the runs' `calls`, `cost_split` and `output_split`.

| Task | tandem | Cheapest other | Behind by | What drives it |
|---|---|---|---|---|
| `work-list` | $0.094 | browser-use $0.065 | 43% | Turns and script length. tandem took 10 turns to browser-use's 8, and wrote about twice the tool input (1.9k tokens to 0.9k). Output cost was $0.030 to $0.014. Tool results were 14.7 KB to 10.5 KB. |
| `form-wizard` | $0.046 | browser-use $0.037 | 22% | Turns. tandem walked the five steps in 7 calls over 8 turns. browser-use did it in 3 calls over 4. Result bytes were close, 6.4 KB to 5.6 KB. |
| `read-thread` | $0.058 | browser-use $0.049 | 18% | Tool result bytes, then an error. tandem's first call returned 14.8 KB. Its second failed with `click: ref e16281 is gone` after the thread changed, which cost a turn. |
| `read-sortable` | $0.030 | Chrome DevTools MCP $0.026 | 14% | Tool result bytes. Same 2 calls on both, but tandem returned 4.3 KB to 2.4 KB, so its cache writes cost $0.022 to $0.016. |
| `flow-settings-save` | $0.069 | browser-use $0.061 | 14% | Tool result bytes and script length. Turns were about even, 9 to 8, but tandem returned 11.9 KB to 4.8 KB and wrote 1.6k tokens of tool input to 1.1k. |

`ui-sheet` is next, 10% behind Playwright MCP, from longer scripts: 1.6k tokens of tool input to 0.9k.

## Pass rate by tier

![Pass rate by tool and tier](pass-rate-by-tier.png)

| Tier | tandem | browser-use | Playwright MCP | Chrome DevTools MCP |
|---|---|---|---|---|
| 22 harder tasks | 22/22 | 22/22 | 22/22 | 22/22 |
| Hard tier | 6/6 | 6/6 | 6/6 | 4/6 |
| Holdout tier | 6/6 | 6/6 | 6/6 | 6/6 |

Median cost by tier:

| Tier | tandem | browser-use | Playwright MCP | Chrome DevTools MCP |
|---|---|---|---|---|
| 22 harder tasks | $0.025 | $0.036 | $0.037 | $0.044 |
| Hard tier | $0.061 | $0.073 | $0.067 | $0.041, with 2 runs at $0 |
| Holdout tier | $0.050 | $0.055 | $0.076 | $0.059 |

tandem's lead is widest on the harder tasks. It is narrower on the hard and holdout tiers, where pages are big or jobs are long. On the holdout tier, which tandem was never tuned on, it was still the cheapest.

Chrome DevTools MCP failed `spa-triage` and `work-reconcile`. In both, the agent's own `evaluate_script` looped on a pager button and never returned. Chrome DevTools MCP has no script timeout, so the runner's 120 second stall rule ended the run. That is the tool's failure, not the fixture's. The runner records no tokens or cost for a stalled run, so these two count as $0. That makes Chrome DevTools MCP's hard tier median and total look lower than they were.

## Limits

- One run per task. A gap under about 10% on one task can be run-to-run noise. The totals and medians across 34 tasks are steadier than any one row.
- Sonnet 5.5 only, through Claude Code. Another model, or another agent loop, may use the tools differently. Runs on different models never compare.
- The tandem team wrote the tasks and the fixtures. Most follow patterns from public benchmarks, and the holdout tier was kept out of tuning. Still, the tasks are not neutral.
- Every task is on a local fixture site. Nothing here says how the tools do on the live web.
- The other tools ran at the pinned versions in the [summary](../baselines/20261130T213001Z.md), each on its own headless browser. tandem ran as the real app, in the background.

## The latest gap check

![Gap check: tandem against browser-use](gap-check-vs-browser-use.png)

Sonnet 5.5, one run each, from `bench/baselines/gap/`. tandem was cheaper on `ui-random-ids`, `chore-bulk` and `form-combobox`, and dearer on `spa-virtual`.

What it can tell you:

- Whether tandem has got cheaper or dearer on these four tasks since the last accepted run.
- How tandem compares with browser-use on them, with the same model and driver.

What it cannot tell you:

- How tandem compares across the suite. These four tasks were picked because tandem cost most on them, and tandem was tuned against them. They are not a fair sample. The baseline above is the suite-wide answer.
- Anything about Playwright MCP or Chrome DevTools MCP, which the gap check does not run.
- Anything finer than a large gap. It is one run per task, so differences of a few percent are within run-to-run noise.
- How an Opus run would look. Runs on different models never compare.
