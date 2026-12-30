# Agent guide

Conventions for agents working in this repo. Read `docs/architecture.md` first. The detail behind these rules is in `docs/agent-workflow.md`. Read its section when a task needs it.

## Brand

Any change to UI, copy, colors, fonts, icons or motion must follow `docs/brand.md`. Read its relevant section before you start. The rules you must always keep:

- Paper and ink: warm off-white and warm charcoal, never pure white or black. Flat surfaces, no blur or gradients. The active tab over a page is the one glass surface.
- Color means agent. The accent appears only on agent activity. Your own actions stay in ink.
- Mono text is the agent's voice. Serif only for onboarding and empty states.
- Wordmark is always lowercase `tandem`.
- Copy is sentence case, short and calm. No exclamation marks, no emoji.
- Motion is 120 to 380 ms, no bounce. Respect Reduce Motion.
- Never hard-code a color or size that has a token. Add new tokens to `docs/brand.md` first.

## Layout

`docs/architecture.md` maps the crates, and each crate's `//!` doc says what it owns. The rules that come with them:

- `crates/` holds libraries, `apps/` binaries, `bench/` the agent benchmark (start at `bench/README.md`), `site/` the website (its own `AGENTS.md`).
- `tandem-core` is plain data, no I/O or async. `tandem-engine` is traits only. DevTools JSON never leaves `tandem-engine-cef`.
- A new agent action goes in `crates/tandem-mcp/src/code/`. A new settings section goes in `tandem-settings`. A new profile file is written and read through `tandem-durable`.
- Call `tandem-v8`'s `init`, never V8's.
- A new telemetry event gets a row in `docs/telemetry.md` and never carries a URL, title, search, typed text or path.
- `tandem-workspace-hack` is generated. Run `just hakari` after changing dependencies or features.
- Run `just sandbox-check` after changing the helper, the bundle, signing or CEF.
- Run `just pip-check` after changing picture in picture or CEF.
- Agents may run `just mem-quick`, `just mem-day`, `just responsiveness-bench`, `just energy` and `just web-bench --check`. `just mem-bench` and full `just web-bench` open windows, so the human runs them.

## Crate boundaries

- The engine never depends on the broker. The broker never depends on the concrete engine.
- Only apps wire the CEF engine into the broker. Broker and MCP tests use a small recording engine of their own, in `tandem-broker/src/test_engine.rs` and `tandem-mcp/tests/support/`. Page behaviour is tested in the engine's pure modules and in a background run.
- MCP tools hold no state. Put logic in the broker and call it.
- New shared types go in `tandem-core` only if two or more crates need them.
- Dependencies go in `[workspace.dependencies]`, then `just hakari` and `just audit`. Never widen the license list in `about.toml`. See "Dependencies" in `docs/agent-workflow.md`.

## Structure and modules

Code must stay easy to read and easy to change. Judge a file by what it does, not how long it is.

- One file owns one thing. If you can't name what a file owns in one short phrase, split it.
- A type or function has one reason to change.
- Depend on traits at boundaries. New behaviour arrives as a new type or module, not another branch in an old `match`. Keep traits small.
- Past about 400 lines of non-test code, ask whether the file still owns one thing. To split, turn it into a directory module (`foo/mod.rs` plus one file per part) before you add the new part.
- A new chrome feature gets its own module under `crates/tandem-ui-mac/src/mac/controller/`, with its views, its build function and its own `impl State` block. Don't grow `controller/mod.rs`.
- A new CEF handler gets its own file under `crates/tandem-engine-cef/src/embed/`. Register it in `embed/client.rs` only.
- Model logic stays in `crates/tandem-ui-mac/src/model/`, as plain data with unit tests, never in the AppKit layer.

## Errors, logging and style

- Libraries: one `thiserror` enum per crate, named `<Crate>Error`. No `anyhow` in libraries. Apps: `anyhow::Result` with `.context(...)`.
- No `unwrap` or `expect` outside tests. The engine returns `EngineError::Unsupported` for things it cannot do yet.
- Use `tracing` with fields, never `println!` or `eprintln!`. Apps log to stderr. Stdout is reserved for MCP.
- `missing_docs` is on. Every public item gets a one-line doc comment. Every crate starts with a `//!` doc saying what it owns.
- `unsafe` is denied workspace wide. If an engine crate needs it, allow it in that crate with a comment.

## Flags

- Every `TANDEM_*` variable is listed in `crates/tandem-core/src/flags.rs`. Add a new one there, read on-off ones with `Flag::is_on`, and run `just flags-doc`. `cargo test` fails if the list and the code disagree.
- Never change a flag's default without the human. A feature that ships loses its flag and its off path.

## Tests

- Unit tests sit in a `#[cfg(test)] mod tests` at the bottom of the file. Cross-crate tests go in `crates/<name>/tests/`. Async tests use `#[tokio::test]`.
- Tests must not need network or CEF. V8 tests run only with `--features v8` (or `code-mode` in `tandem-mcp`).
- Code that reads or builds DevTools messages goes in a pure module, such as `tandem-engine-cef/src/agent/navigation.rs` or `cdp.rs`. `scripts/check/agent-check.py` calls agent tools on a background-launched app.

## Working with the browser

The human is almost always working on the same Mac at the same time. Work in the background and leave their screen alone.

- Drive tandem with the `tandem` MCP server's `execute` tool. Read pages through `tandem.snapshot`, not screenshots.
- Each checkout has its own profile, socket and `target/`. See "Worktrees and builds" in `docs/agent-workflow.md`.
- Never use desktop controls: no `osascript` or System Events, no simulated keys or clicks, no `cliclick`, no computer-use tools, no `screencapture`, and no focusing, moving, hiding or quitting windows or apps.
- You may run the real app without asking, only launched in the background with `open -g` and a temp profile, as `scripts/dev/launch-test.sh` does. Quit it with SIGTERM. Keep each run short. Never `just shell`, `just chrome` or plain `open`.
- Verify UI changes with unit tests on the model, logs, and a background run when needed. See a chrome change with `just snapshot <path.png>`. When something needs a human eye, build it and ask the human, listing exactly what to look at.
- If a task truly needs the desktop, stop and ask first. Say what you will do and for how long. A yes covers that one task only.

## Long commands

- Run a build or check that may take over two minutes as a background task that wakes you when it exits, and write its output to a log. Never `sleep` or poll for it.
- Give it `</dev/null`, so nothing can wait on input. Look at the log once early on: no output and no compiler running means it is stuck, not slow.
- While it runs, do other work or end your turn.

## Speed

The goal is the web feeling like a native Mac app, with less memory than other browsers. Fix speed and feel in tandem first. Patch CEF only when a measured limit sits inside CEF. Keep each patch small, behind a switch where possible, and measure its speed and memory.

## Benchmarks

- After every change to agent tools, run `just bench-size`. When a change may alter what agents do, also run `just bench-gap`.
- Never run the full `just agentbench` suite or `just bench-release` unless the human asks for it by name.
- Before you try an idea for agent tools, read `bench/experiments/`. A measured loss gets an entry there and its branch stays local.

## Merging

`main` needs the `ci` check and one approval from the human, the code owner. Open the pull request and hand it to the human. Never merge one yourself, and never bypass the ruleset with `gh pr merge --admin` or anything else.

## Before you finish

- Run `just ci`. It checks only the crates your branch can affect.
- If you touched `tandem-codemode`, `tandem-v8`, `tandem-recipes` or `tandem-mcp/src/code`, run `just check-v8`. If you touched `tandem-engine-cef` or `apps/tandem-shell`, run `just check-cef`. If you touched `site/`, run `just check-site`.
- A failing perf budget in `crates/tandem-ui-mac/tests/perf/` is a regression. Don't raise the budget.
- After deleting or moving code, run `just dead-code`.
- For a UI change, ask the human to check the items of `docs/smoke-test.md` it touches, or the whole list for the shell, engine or session.
- Ask CodeRabbit only on bigger or riskier PRs. See `docs/agent-workflow.md`.

## Docs

Short sentences. Sentence case headings. No em dashes.
