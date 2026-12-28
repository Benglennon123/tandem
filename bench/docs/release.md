# Release benchmark

The benchmark behind every public claim about tandem's cost. It is set up so a claim holds when someone else runs it, and so we cannot tune the method to the result.

Not run yet. It must be run, and its report kept, before any release or post claims a cost number. Until then the numbers in `bench/results/` are one run per task and are not claims.

Run it before each release that claims a number. Only the human runs it: about 408 Sonnet runs, a few hours, with a tandem window showing for a few seconds per tandem run.

```sh
just bench-release --dry-run                  # print the plan
just bench-release                            # run it
just bench-release --resume target/agentbench/<time>.json   # after a usage limit
just bench-release --from target/agentbench/<time>.json     # report again, no model
```

## The rules

1. **Fixed in advance.** `bench/release/protocol.toml` names the model, the harnesses, the tasks, the runs per task, the seed, the error rate, the pass margin and the resamples. It changes only in its own commit, before the run it is for, with its `version` bumped. Never after seeing a run.
2. **Committed code.** The run refuses a build with uncommitted changes. `--allow-dirty` runs anyway, and its report makes no claim.
3. **Every run counts.** No run is dropped or rerun for a better number. A failed run is a fail, whatever failed. The only runs not scored are those the model refused for a usage limit, which the runner never stores. Finish them with `--resume`, which refuses unless the driver, build, model, harness versions and protocol all match.
4. **Complete or nothing.** A report on an incomplete run states no claim.
5. **One analysis.** The report computes the verdicts. Nobody picks a different statistic afterwards.
6. **Publish everything.** The results file, its report and the protocol go in `bench/baselines/release/`, whether the claims hold or not.

## The design

- **Tasks.** The 22 harder tasks, the 6 hard tier tasks and the 6 written as holdout tasks, 34 in all. See [methodology](methodology.md). They run offline on the fixture server, and the server's record decides a pass, not the page.
- **Harnesses.** tandem, browser-use, Playwright MCP and Chrome DevTools MCP, pinned to exact versions in `bench/runner/src/run/harness.rs`. Same model, prompt, step limit and fresh profile for each.
- **Repeats.** 3 runs per task and harness. The model answers differently each time, so one run per task cannot separate a real gap from noise.
- **Order.** Each repeat is a block with every task on every harness once, shuffled from the seed. Drift over the hours, such as a slow hour, a driver update or a warmer prompt cache, spreads evenly over the harnesses instead of landing on whichever ran last. A run stopped part way still has balanced blocks.

## The analysis

The question: does tandem cost less per task than each other tool, at a pass rate no worse?

- **Cost per task.** For each task, tandem's mean cost over its runs divided by the other tool's. Averaged over tasks on the log scale, a geometric mean, so each task weighs the same and a 2x saving and a 2x loss cancel. Cost is the driver's own figure for each run.
- **Intervals.** A two-level bootstrap: resample the tasks, then each task's runs on each side, 10,000 times from the seed. The interval carries both the spread across kinds of task and the model's run to run noise. The same file always gives the same interval.
- **Several comparisons.** tandem is compared with three tools, so the 5% error rate is split over them (Bonferroni). Each interval is at 98.3%, and every claim in a report holds together at 5%.
- **Pass rate.** tandem's pass rate less the other's, with the same bootstrap. It counts as no worse when the interval's low end is above minus 5 points.
- **Verdict.** "Cheaper" when the cost interval lies wholly below 1 and the pass rate is no worse. "Costlier" when it lies wholly above 1. Otherwise "not shown".
- **Missing cost.** A run with no cost recorded is left out of cost, counted in the report, and its task dropped from that comparison if no run on one side has a cost. It still counts for pass rate.
- **Holdout.** tandem was never tuned on the 3 holdout tasks. There were 6 until protocol version 2. Tool experiments had run the other 3, so they no longer count. The report gives the cost ratio at 95%, for reading only, since 3 tasks are too few for a claim. A real saving should show there too. If it does not, say so beside any claim.
- **Noise.** Per harness, how much one task's cost varies from run to run. If it is large, the next protocol version needs more runs.

## What a claim says

The report writes each supported claim in full, for example:

> tandem costs 23% less per task than Playwright MCP (98.3% interval: 16% less to 29% less), at a pass rate no more than 5 points lower. 34 tasks, 3 runs each, on claude-sonnet-5-5.

Quote it as written, with the interval and the model, and link the report. Do not round it up, drop the interval, or carry it to another model.

## What it does not show

- **Other models.** A claim holds for the model it ran on. Another model needs its own run.
- **Other kinds of work.** The tasks are ours. The holdout tier and the online subsets in [methodology](methodology.md) are the checks that a gain carries over.
- **Ability.** Most tools pass nearly every task here, so this measures cost at the same pass rate, not which tool copes with more.
- **Wall time.** tandem runs as a real app with a window. The others run headless. Time is in the raw results but makes no claim.
- **Memory.** See `just mem-bench` in [performance](../../docs/performance.md).

## Pilot

The single-run baseline `20261130T213001Z`, read with this analysis as if it had one run per task, gave ratios of 0.83 against browser-use (98.3% interval 0.75 to 0.92), 0.77 against Playwright MCP (0.71 to 0.84) and 0.69 against Chrome DevTools MCP (0.60 to 0.78). On the holdout tasks, the ratio against browser-use was 0.92 with a 95% interval of 0.85 to 1.01, so no saving shown there. These are a guide for planning, not claims: one run per task breaks the protocol.

## Run it on your own Mac

You need macOS, Xcode command line tools, Rust, `just`, `cmake`, `ninja`, Node for `npx`, `uv` for `uvx`, and Claude Code signed in. See [setup](../../docs/setup.md).

```sh
just bundle-shell        # builds tandem on the official CEF download if our codec build is absent
just bench-release
```

Your numbers will not match ours exactly: the model varies, and so may your Claude Code version. The claims should. If a claim fails on your run, tell us, with your results file.
