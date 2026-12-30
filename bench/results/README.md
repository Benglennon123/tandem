# What makes a browser agent cheaper

We gave four browser tools the same 34 tasks, the same model and the same agent loop, three times each. Almost every run passed. The bill was very different.

On Sonnet 5.6, tandem cost 37% less per task than Playwright MCP and 45% less than Chrome DevTools MCP. Against browser-use it cost 29% less as run. About half of that gap comes from how the prompt cache treated browser-use here. With that evened out, it is 16%.

The run is [`20261228T134405Z`](../baselines/release/20261228T134405Z.md): 408 runs on 28 December 2026, on `claude-sonnet-5-6` through Claude Code 2.1.358. It cost $21.81 at list prices. The tandem team built one of the tools and wrote the tasks, so read [the limits](#limits) too.

## Result

| Tool | Passed | Mean cost per run | Turns per run | Median time |
|---|---|---|---|---|
| tandem | 102/102 | $0.040 | 5.0 | 12.0 s |
| browser-use 1.0.12 | 102/102 | $0.049 | 5.4 | 14.8 s |
| Playwright MCP 0.0.88 | 101/102 | $0.057 | 9.1 | 15.2 s |
| Chrome DevTools MCP 1.17.0 | 100/102 | $0.070 | 9.6 | 15.3 s |

Cost, turns and time leave out Chrome DevTools MCP's two failed runs, which record no cost. In both, a script the agent wrote hung and never returned.

The claims, as the [protocol](../release/protocol.toml) fixed them before the run. All three hold together at a 5% error rate:

- tandem costs 29% less per task than browser-use (98.3% interval: 18% less to 40% less), at a pass rate no more than 5 points lower. 34 tasks, 3 runs each, on claude-sonnet-5-6.
- tandem costs 37% less per task than Playwright MCP (98.3% interval: 27% less to 45% less), at a pass rate no more than 5 points lower. 34 tasks, 3 runs each, on claude-sonnet-5-6.
- tandem costs 45% less per task than Chrome DevTools MCP (98.3% interval: 35% less to 54% less), at a pass rate no more than 5 points lower. 34 tasks, 3 runs each, on claude-sonnet-5-6.

These are averages of each task's cost ratio, so every task counts the same. On the total bill the gaps are smaller: 18%, 30% and 41%.

## Quote the browser-use number with care

Text the model has seen in the last hour is cached and costs a fortieth of new text here. Most tools put their instructions in their tool definitions, which come first and stay cached from run to run. browser-use sends most of its guidance as server instructions. About 1,600 tokens of them were paid for again in all 102 of its runs. The likely reason is that Claude Code places them after text that changes every run.

That is a real cost in this setup. But each run here starts fresh in a new folder, which makes it bigger than in one long session. So we priced the runs again with the cache treating every tool alike, and once with nothing cached at all:

| Against | As run | Equal cache | Nothing cached |
|---|---|---|---|
| browser-use | 29% less (18% to 40%) | 16% less (2% to 29%) | 7% less, not shown |
| Playwright MCP | 37% less (27% to 45%) | 37% less (27% to 46%) | 43% less (36% to 49%) |
| Chrome DevTools MCP | 45% less (35% to 54%) | 46% less (35% to 55%) | 62% less (56% to 66%) |

The leads over Playwright MCP and Chrome DevTools MCP hold every way. The lead over browser-use is real but modest, and gone for a one-off task with a cold cache. We thought of this check after seeing the run, so it is not part of the protocol. [`equal_cache.py`](equal_cache.py) does it again.

## Where the money goes

![Mean cost per run, split by kind of token](cost-by-part.png)

What the model writes costs about the same whichever tool it has: $0.011 a run on three of the four, and $0.014 on Chrome DevTools MCP. The difference is what gets put in front of it. New context, mostly tool results, is 60% to 71% of every tool's bill.

Four things go with a lower bill. This run compares whole tools, so these are patterns in the data. It did not switch one feature at a time, so it can't prove how much each one saves.

**1. Fewer round trips.** Playwright MCP and Chrome DevTools MCP take about 9 turns a run, mostly one click or one look at a time. tandem and browser-use take about 5, because the agent writes a short script that does several steps. Each extra turn returns more page and reads the whole conversation again.

**2. Smaller answers.** Playwright MCP returned 16 KB of results a run and Chrome DevTools MCP 14 KB. tandem returned 9 KB and browser-use 8 KB.

**3. Text over pictures.** browser-use took a screenshot in 31 of 102 runs, at about 1,700 tokens each. That was 11% of its bill. tandem's agents took none. tandem's widest leads are on pages with popups, banners and lookalikes, such as `ui-distractor` and `ui-cookie-banner`. There browser-use averaged over three screenshots a run.

**4. Small, stable instructions.** Chrome DevTools MCP starts each run with about 15,300 tokens of context, against 4,200 for tandem. Cached, that is cheap per turn, but it is read again on every turn. Instructions that miss the cache cost far more, as browser-use shows above.

Fewer bytes alone are not enough. Our [experiments](../experiments/README.md) tried several ways to trim what tandem returns. Folding lines the agent had already seen cut the bytes, but the agent took more turns to find its place. The saving has to leave the agent sure of where it is.

## Where tandem loses

![tandem against the cheapest other tool, per task](per-task-vs-cheapest.png)

tandem was cheaper than every other tool on 28 of 34 tasks. The six it lost:

| Task | tandem | Cheapest other | Dearer by | What the runs show |
|---|---|---|---|---|
| `read-reference` | $0.058 | Playwright MCP $0.037 | 57% | One 1 MB page. tandem returned 22 KB of it, Playwright MCP 9 KB |
| `spa-triage` | $0.197 | browser-use $0.139 | 41% | 14 turns to 9. Clicks that changed nothing, then a hunt for the way back |
| `read-deep` | $0.030 | Playwright MCP $0.027 | 12% | Slightly larger results |
| `work-list` | $0.069 | browser-use $0.062 | 11% | 7.3 turns to 6, and more output |
| `read-thread` | $0.060 | browser-use $0.054 | 11% | One run took 8 turns |
| `chore-bulk` | $0.050 | browser-use $0.046 | 9% | More output, slightly larger results |

They share a pattern: long pages and long lists. That is where tandem has the most to gain next.

## Holdout tasks

Three tasks were never run while choosing a change to tandem. There it cost 28% less than browser-use (95% interval: 8% to 43%), 43% less than Playwright MCP and 57% less than Chrome DevTools MCP. With equal caching, the browser-use figure is 20% and its interval includes no difference. Three tasks are too few for a claim.

## What we fixed before the run

A trial run found problems in our own setup. All were fixed and committed before the release run started.

- **Leaked notes.** Claude Code loaded the maintainer's notes on tandem into every agent, about 6,800 tokens a run, because runs started inside the repo. They now start in an empty folder with that memory off.
- **Stalled runs could pass.** A run that hung passed if the page happened to be right by then. It now fails, as the method always said.
- **Holdout tasks that weren't.** Three of the original six had been used in tool experiments. They no longer count as holdout.
- **Old versions.** The three other tools moved to their latest releases, and the model from Sonnet 5.5 to 5.6.

The results published here before, from 30 November 2026, were one run per task and probably had the leaked notes too. Don't quote them. The file is kept because the [experiments](../experiments/README.md) compare against it.

## Limits

- One model, through one agent loop. Another model or client may use the tools differently and cache them differently.
- We wrote the tasks. Most follow patterns from public benchmarks, but they are not neutral, and tandem was tuned on some of them.
- Every task runs on a local test site. This says nothing about the live web.
- Nearly every run passed, so this compares cost, not ability.
- tandem ran as the real app, hidden in the background. The others ran headless. Time makes no claim.
- Costs are list prices. The runs used a Claude subscription.

## Run it again

```sh
just bench-release
```

See [the release benchmark](../docs/release.md) for the method and what you need. `uv run bench/results/plot.py` makes the charts again. To redo the cache check:

```sh
python3 bench/results/equal_cache.py bench/baselines/release/20261228T134405Z.json equal > /tmp/equal.json
just bench-release --from /tmp/equal.json
```

If your results disagree with ours, tell us and send the results file.

## The gap check

![Gap check: tandem against browser-use](gap-check-vs-browser-use.png)

A quick check we use while working, one run each on four tasks picked because tandem cost most on them. It is not a fair sample. The kept runs are from November, with the leaked notes, so accept new ones before reading much into a change.
