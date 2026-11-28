# Agent benchmarks

How we measure how well agents use tandem. This is a plan. Nothing here is built yet.

The goal is a fixed bar that any engine must clear. We set the tasks now, then build the engine to pass them.

## The rule

The runner reaches tandem only through the MCP tools. It never calls an engine or the broker.

- The same tasks score the light engine, Chromium, and the single engine that replaces them.
- The same tasks score other harnesses, such as Playwright MCP and browser-use, as baselines.
- A missing tool shows up as failed tasks, not as a special case in the runner.

## Two stages

1. Local first. Tasks on fixture sites served from localhost. Fast, offline, the same result every run. This is where we develop.
2. Online validation. Public benchmarks on realistic and live sites. This is where we check that local wins carry over.

A change is judged locally. Online runs confirm it before a release.

## Local tasks

Each fixture is a small site served by the runner on `127.0.0.1`. The server records what happened, so a check reads server state, not the page.

Each task targets one capability, so a failure names what broke.

| ID | Capability |
|---|---|
| `nav-links` | Follow links across pages |
| `nav-pagination` | Find an item on page 4 of a list |
| `nav-back` | Go back and pick a different result |
| `form-text` | Fill and submit a contact form |
| `form-select` | Choose from a dropdown |
| `form-check` | Checkboxes and radio buttons |
| `form-date` | A date picker |
| `form-upload` | Upload a given file |
| `form-validate` | Fix a field the form rejects |
| `form-enter` | Submit a search with Enter |
| `spa-fetch` | A list loaded with `fetch` |
| `spa-route` | Client-side routing with `pushState` |
| `spa-scroll` | Content that loads on scroll |
| `spa-late` | A button that appears after a delay |
| `ui-modal` | Act inside a modal, then close it |
| `ui-menu` | A dropdown menu opened by click |
| `ui-hover` | A menu that opens on hover |
| `ui-iframe` | A form inside an iframe |
| `ui-shadow` | A control inside shadow DOM |
| `ui-popup` | An OAuth-style popup that reports back |
| `auth-login` | Sign in, then reach a members page |
| `auth-session` | Stay signed in across pages and tabs |
| `auth-storage` | State kept in `localStorage` across loads |
| `read-table` | Answer a question from a table |
| `read-long` | Find one fact in a long page |
| `read-multi` | Combine facts from three pages |
| `flow-cart` | Add two items to a cart and check out |
| `flow-settings` | Change a setting, then confirm it stuck |

### tandem tasks

No public benchmark covers working beside a human. These use a scripted human on the runner's side.

| ID | Capability |
|---|---|
| `human-captcha` | Call `request_human` at a challenge, resume after `hand_back` |
| `human-cookies` | Use a login the human made in the shared cookie jar |
| `human-tabs` | Work in agent tabs without touching the human's tabs |

## Online validation

| Benchmark | Tasks | When |
|---|---|---|
| WebArena-Verified | Fixed subset of about 100, self-hosted in Docker | Nightly or by hand |
| Online-Mind2Web | Fixed subset of about 50, live web | Before a release |

The subsets are listed by task ID in the repo, so every run uses the same tasks. Online-Mind2Web is noisy, so compare it over several runs, never one.

## Task format

One TOML file per task.

```toml
id = "form-select"
tags = ["forms"]
start = "/shop/filters"
goal = "Show only red shirts in size M, then open the first result."
max_steps = 15

[check]
kind = "server"        # server, url or answer
expect = { color = "red", size = "M", opened = "shirt-104" }
```

- `server` reads what the fixture server recorded.
- `url` matches the tab's final URL.
- `answer` compares the agent's final text with an expected value.

## Metrics

Each task run records:

- pass or fail
- tokens in and out
- tool calls and steps
- wall time
- snapshot bytes, total and largest
- tool errors by kind
- human steps, for the tandem tasks

A suite run reports the pass rate and the medians, by tag. Each task runs 3 times by default. Results go to `target/agentbench/<time>.json` with the model, the build and the machine.

## Driver and models

The runner does not hold its own agent loop. It drives Claude Code headless (`claude -p --output-format stream-json`) with one MCP config per harness under test. The loop is then the same for every harness, and the stream gives tokens and tool calls.

- Claude Opus 5.5 runs on the human's Claude Code subscription. No API key in the runner.
- Open models, such as DeepSeek V4.1 Flash, run through the same driver with `ANTHROPIC_BASE_URL` and the model set by environment. A model without an Anthropic-compatible endpoint gets a second driver later.
- Claude Code's own web tools are off: `WebFetch`, `WebSearch` and `Bash`. Only the harness under test can reach a page.
- Every harness gets the same prompt, step limit, fresh profile and headless mode.
- The model, driver version and harness version go in the results.

## Baselines

The same tasks run through each harness, with the same model.

| Harness | Why |
|---|---|
| tandem | The thing we measure |
| Playwright MCP | The common default, accessibility snapshots |
| Chrome DevTools MCP | Chromium over DevTools, Google's tools |
| browser-use | A popular agent-first harness, run as an MCP server |
| T3 Code browser | Only if its tools can be driven by a script. Otherwise a manual run on a subset |
| No browser | `WebFetch` only, on the `read` tasks. The floor |

Harnesses that drive the human's own browser or desktop, such as Claude in Chrome, are left out. They take over the screen.

Runs add up: 31 tasks, 3 runs and 5 harnesses is about 465 runs per model. Run every harness on the local suite. Online subsets run tandem and one baseline unless a release needs more.

To compare two builds, run both on the same tasks and compare the files.

## Layout

- `apps/tandem-agentbench`: the runner, the agent loop and the fixture server.
- `apps/tandem-agentbench/fixtures/`: the fixture sites.
- `apps/tandem-agentbench/tasks/`: one TOML file per task, plus the online subset lists.
- `just agentbench`: run the local suite against `tandemd`.

The runner's own unit tests run offline in `cargo test`. Suite runs call a model, so they stay out of `just ci`.

## Plan

1. Write the fixture server and 5 tasks: `nav-links`, `form-text`, `form-select`, `spa-fetch`, `read-table`. Run them by hand against `tandemd` to prove the loop.
2. Add the runner: the Claude Code driver, one MCP config per harness, checks, metrics and the results file.
3. Fill in the rest of the local tasks.
4. Record the first baseline with Opus 5.5: tandem today, Playwright MCP, Chrome DevTools MCP and browser-use.
5. Repeat the baseline with DeepSeek V4.1 Flash.
6. Add the WebArena-Verified subset and its Docker setup.
7. Add the Online-Mind2Web subset with its judge.
8. Use the local suite to judge the new engine as it lands.

## Not covered

- Screenshot-only tasks, such as VisualWebArena. tandem reads pages through `snapshot`.
- Desktop tasks, such as OSWorld.
- Page load speed and memory. See [performance](performance.md).
