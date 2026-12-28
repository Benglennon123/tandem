# Browser agent benchmark

A benchmark for the tools a browser agent uses. tandem is one entry. Playwright MCP, Chrome DevTools MCP and browser-use are the others.

Status: first results published on 28 December 2026. On Sonnet 5.6, tandem cost 37% less per task than Playwright MCP and 45% less than Chrome DevTools MCP, at a pass rate no worse. Against browser-use it cost 29% less as run, and 16% less with prompt caching evened out. See [what makes a browser agent cheaper](results/README.md).

The benchmark lives in the tandem repo and is run by the tandem team. The tasks, checks and kept results are here so they can be read and rerun. The format may still change.

## What it measures

The tool changes. The model and the agent loop stay fixed. Every tool gets the same model, system prompt, task prompt, step limit and a fresh browser profile, so a difference in the results comes from the tool.

- Cost per task, in dollars, is the headline.
- Pass rate, tokens, turns and wall time sit beside it.

A cheaper tool that fails more tasks does not win. Compare cost at the same pass rate, and compare runs only on the same model.

The agent loop is Claude Code, run headless with only the tool under test reachable. Each task's check reads what the fixture server recorded, not the page, so a pass does not depend on how the tool shows a page.

## Tiers

| Tier | Tasks | What it shows |
|---|---|---|
| Local | One capability per task, on small fixture sites on `127.0.0.1` | That a tool can do the basics. Most tools pass most of these |
| Harder | Patterns from public benchmarks: filters, comboboxes, wizards, virtual lists | Where agents and engines struggle most |
| Hard (`hard` tag) | Pages too big to read whole, and long jobs over many steps | Which tool copes better when every tool can pass |
| Holdout (`holdout` tag) | Three tasks no tool is ever tuned on | Whether a gain carries over |
| Human (`human` tag) | Working beside a scripted human | tandem only today. Other tools skip them |
| Online | Fixed subsets of WebVoyager, Online-Mind2Web and WebArena-Verified | Whether local wins hold on real sites |

Local, harder, hard and holdout tasks run offline and give the same result every run. Online tasks need the live web or Docker, and a judge model scores them.

## Run it

You need Rust, Claude Code signed in, and for the baselines `npx` and `uvx`. Each command below runs from the repo root.

```sh
just agentbench-tasks                        # check every task file and list the tasks
just agentbench-serve                        # serve the fixture sites on 127.0.0.1:8740
just agentbench --harness playwright         # run the local suite on one tool
just agentbench --harness chrome-devtools --tag hard --runs 1
just agentbench --harness browser-use --task nav-links
just agentbench --harness tandem             # needs the app: just bundle-shell first
just agentbench-report target/agentbench/<time>.json
```

For a number to publish, run the release benchmark instead: `just bench-release`. It runs a protocol fixed in advance, 3 runs per task in a shuffled order, and reports which claims hold, with intervals. See [release](docs/release.md).

Pass `--harness` more than once to run several tools on the same tasks. Sonnet 5.5 runs by default. `--model` picks another. Each run's stream and results go to `target/agentbench/`.

A suite run calls the model for every task, tool and attempt, so it costs real money. Start with one task and `--runs 1`.

## Portable and tandem-only

Portable today:

- The fixture server, the task files, the checks and the result format. None of them know about tandem.
- The Playwright MCP, Chrome DevTools MCP and browser-use harnesses, pinned to exact versions.

tandem-only today:

- The tandem harness launches the tandem app on macOS and cleans it up after each run.
- The `human-*` tasks need a human channel, which only tandem has.
- Tier 1, `just bench-size`, measures what tandem's own tools return, with no model.
- The bot signals probe, `just bench-size --probe bench/probe/signals`, drives tandem with no model. Its task, `probe-signals`, is portable: any tool's run records the same signals.
- The runner's harness list is closed. A new tool means a new entry in `runner/src/run/harness.rs`.

## Layout

- `runner/`: the Rust crate `tandem-agentbench`. The fixture server, checks, the runner and the reports.
- `tasks/`: one TOML file per task. `tasks/online/` holds the online subsets.
- `fixtures/`: the fixture sites.
- `files/`: files a task asks the agent to upload.
- `size/`: tier 1 scripts and their budgets, for tandem.
- `sites/`: the site compatibility suite: the site list, the local feature list, the journeys, the wide pass's Tranco list, the in-page probe, the journey step, the Chrome driver, and the bot detection comparison (`fingerprint.mjs`). Not an agent benchmark: it checks that sites work in tandem as in Chrome. `just site-compat`, `just site-features`, `just site-journeys`, `just site-wide` and `just fingerprint`. See [site compatibility](../docs/site-compat.md).
- `probe/`: scripts `just bench-size --probe` runs with no budgets. `probe/signals/` checks how automated an agent's input looks to a page.
- `baselines/`: kept results, with a Markdown summary of each. `baselines/gap/` holds the gap check's references.
- `baselines/web/`: `just web-bench` results, the browserbench.org speed benchmarks in tandem and Chrome. See the Web benchmarks section of [performance](../docs/performance.md).
- `scripts/`: the online task importer and the WebArena-Verified Docker setup.
- `release/protocol.toml`: the release benchmark's protocol, fixed before each run.
- `baselines/release/`: every release run, with its report.
- `docs/release.md`: how the release benchmark makes claims that hold.
- `experiments/`: ideas tried and not shipped, with what to change before trying again.
- `docs/methodology.md`: the full method. Tasks, checks, metrics, harnesses and how to keep a result.

See [the methodology](docs/methodology.md) for the details.
