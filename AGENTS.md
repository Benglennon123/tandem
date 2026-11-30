# Agent guide

Conventions for agents working in this repo. Read `docs/architecture.md` first.

## Brand

Any change to UI, copy, colors, fonts, icons or motion must follow `docs/brand.md`. Read its relevant section before you start. The rules you must always keep:

- Paper and ink: warm off-white and warm charcoal, never pure white or black. Flat surfaces, no blur or gradients.
- Color means agent. The accent appears only on agent activity. Your own actions stay in ink.
- Mono text is the agent's voice. Serif only for onboarding and empty states.
- Wordmark is always lowercase `tandem`.
- Copy is sentence case, short and calm. No exclamation marks, no emoji.
- Motion is 120 to 380 ms, no bounce. Respect Reduce Motion.
- Never hard-code a color or size that has a token. Add new tokens to `docs/brand.md` first.

## Layout

- `crates/` holds libraries. `apps/` holds binaries. `bench/` holds the agent benchmark, its runner included.
- `crates/tandem-core`: shared plain-data types, including the agent contract (`action.rs`, `snapshot.rs`). No I/O, no async.
- `crates/tandem-engine`: engine traits only. A page does everything through `Page::act` and `Page::snapshot`.
- `crates/tandem-engine-cef`: the engine. Chromium through CEF runs every tab, the human's and the agents'. `agent/` drives an agent's tab, through in-process DevTools in `embed/devtools.rs`. DevTools JSON never leaves this crate. See `docs/adr/0026-chromium-only.md` and `docs/adr/0027-agent-actions-and-snapshots-on-chromium.md`.
- `crates/tandem-session`: site permissions, kept outside the engine. Chromium keeps cookies and storage.
- `crates/tandem-broker`: all tab state and policy.
- `crates/tandem-mcp`: MCP tools, `execute` and `screenshot` (ADR 0031). Thin layer over the broker. `code/` holds the code mode API, where a new agent action goes.
- `crates/tandem-codemode`: runs agent-written JavaScript in a sandboxed V8 isolate, for code mode.
- `crates/tandem-v8`: the one V8 platform per process. Call its `init`, never V8's.
- `crates/tandem-recipes`: recipes, code mode scripts that worked, kept per site and replayed without the model. The format, the store, `locate` and the save rules. Behind `TANDEM_RECIPES=1`. See `docs/adr/0029-recipes-replay-a-task-without-the-model.md`.
- `crates/tandem-settings`: the settings file. New settings sections go here.
- `crates/tandem-history`: browsing history in SQLite, with frecency ranking.
- `crates/tandem-import`: reads other browsers' bookmarks and history.
- `crates/tandem-favicons`: site icons fetched before a first visit, cached by origin in the profile, and made to read on their tile.
- `crates/tandem-telemetry`: anonymous usage, error and crash reports. Every event is listed in `docs/telemetry.md`. A new event gets a row there, and never carries a URL, title, search, typed text or path.
- `crates/tandem-memory`: the memory a browser's process tree holds, by process role.
- `crates/tandem-ui-mac`: native macOS browser chrome (`model` is cross-platform plain data, `mac` is AppKit).
- `crates/tandem-passkeys`: WebAuthn passkeys through the macOS system manager.
- `crates/tandem-access`: the macOS permissions sites need through tandem (camera, microphone, location, Bluetooth and more), read and asked for up front.
- `apps/tandem-shell`: the visible browser app, plus the broker and MCP server on a background thread.
- `apps/tandem-mcp-stdio`: builds `tandem-mcp`, the stdio-to-socket bridge and client setup CLI.
- `apps/tandem-memstat`: `just mem` reads a running tandem. `just mem-bench` compares browsers and opens windows, so the human runs it. `just mem-quick` compares tandem with variants of itself on local fixture pages, in the background, so agents may run it.
- `bench/`: the agent benchmark, kept apart so it can stand alone. `bench/runner` is its Rust crate, `tandem-agentbench`: the fixture server on 127.0.0.1, checks and the runner. `bench/tasks`, `bench/fixtures`, `bench/files` and `bench/size` hold its data, and `bench/baselines` the kept results. Start at `bench/README.md`. The method is in `bench/docs/methodology.md`.
- `site/`: the public website, in Astro. It has its own `AGENTS.md`.
- `docs/adr/`: one record per significant decision.

## Crate boundaries

- The engine never depends on the broker. The broker never depends on the concrete engine.
- Only apps wire the CEF engine into the broker. Broker and MCP tests use a small recording engine of their own, in `tandem-broker/src/test_engine.rs` and `tandem-mcp/tests/support/`. It records calls and pretends to load nothing. Page behaviour is tested in the engine's pure modules and in a background run.
- MCP tools hold no state. Put logic in the broker and call it.
- New shared types go in `tandem-core` only if two or more crates need them.
- Add dependencies to `[workspace.dependencies]` in the root `Cargo.toml`, then use `foo.workspace = true` in the crate.

## File size and modules

- Split code by responsibility, not by convenience. One file owns one thing.
- A file holds at most 500 lines of non-test code. `scripts/check/check-file-size.sh` enforces this in `just ci`. Aim for under 300.
- When a file nears the limit, turn it into a directory module (`foo/mod.rs` plus one file per part) before adding more.
- A new chrome feature gets its own module under `crates/tandem-ui-mac/src/mac/controller/`, with its views, its build function and its own `impl State` block. Don't grow `controller/mod.rs`.
- A new CEF handler gets its own file under `crates/tandem-engine-cef/src/embed/`. Register it in `embed/client.rs` only.
- Model logic stays in `crates/tandem-ui-mac/src/model/`, as plain data with unit tests, never in the AppKit layer.

## Errors

- Libraries: one `thiserror` enum per crate, named `<Crate>Error`. No `anyhow` in libraries.
- Apps: `anyhow::Result` with `.context(...)` on fallible calls.
- No `unwrap` or `expect` outside tests. Clippy enforces this.
- The engine returns `EngineError::Unsupported` for things it cannot do yet.

## Logging

- Use `tracing`. Never `println!` or `eprintln!`. Clippy enforces this.
- Log with fields: `tracing::info!(%agent, %tab, "tab opened")`.
- Apps set up `tracing-subscriber` and write to stderr. Stdout is reserved for MCP.

## Tests

- Unit tests sit in a `#[cfg(test)] mod tests` at the bottom of the file.
- Cross-crate or end-to-end tests go in `crates/<name>/tests/`.
- Async tests use `#[tokio::test]`.
- Tests must not need network or CEF. V8 tests run only with `--features v8` (or `code-mode` in `tandem-mcp`).
- Code that reads or builds DevTools messages goes in a pure module, such as `tandem-engine-cef/src/agent/navigation.rs` or `cdp.rs`, so its tests run without CEF. `scripts/check/agent-check.py` calls agent tools on a background-launched app.

## Code style

- `missing_docs` is on. Every public item gets a one-line doc comment.
- Every crate starts with a `//!` module doc saying what it owns.
- `unsafe` is denied workspace wide. If an engine crate needs it, allow it in that crate with a comment.

## Working with the browser

The human is almost always working on the same Mac at the same time. Work in the background and leave their screen alone.

- Use the `tandem` MCP server's `execute` tool, which runs JavaScript against the `tandem` API (`tandem.openTab()`, `tandem.navigate`, `tandem.snapshot`, `tandem.click`, `tandem.typeText`). Read pages through `tandem.snapshot`, not screenshots.
- For development, run the app in the background as described below and reach it over MCP on its socket. There is no headless daemon.
- Each checkout runs on its own profile and socket (`scripts/dev/dev-env.sh`), so builds from different worktrees run side by side and never touch the human's everyday tandem. `TANDEM_DEV_SHARED=1` opts back into the shared defaults.
- Every worktree has its own `target/`. A new one starts from the main checkout's build (`scripts/dev/seed-target.sh`): an APFS clone, with unchanged files given the base's timestamps, so only crates you change and their dependents compile. Run `just setup` once per clone of the repo to enable the hook that does this. Build recipes in the justfile seed too. A pull in the main checkout rebuilds the base in the background, and `just warm-base` does it by hand.
- `just ci` frees the `target/` of merged or idle worktrees on its own. `just clean-stale` lists them and `just clean-stale --yes` deletes them by hand. Sizes it prints count cloned files in full, so the real disk freed can be less.
- Never use desktop controls. That means no `osascript` or System Events, no simulated keys or clicks, no `cliclick`, no computer-use tools, no `screencapture`, and no focusing, moving, hiding or quitting windows or apps.
- You may run the real app without asking, as long as it launches in the background. Launch it through Launch Services without activating (`open -g`), with `TANDEM_LAUNCH_BACKGROUND=1` and a temp profile, socket and CEF cache passed by `--env`, as `scripts/dev/launch-test.sh` does. Reach it over MCP on that socket. Quit it with SIGTERM when you are done, never by killing it. Its window still shows in front of the human's work while it runs, so keep each run short.
- Never launch the app in a way that takes focus. That means no `just shell`, no `just chrome` and no plain `open`.
- `just launch-test` times and checks launches this way. Measure launch with it, not with a script of your own. See `docs/performance.md`.
- Verify UI changes with unit tests on the model in `crates/tandem-ui-mac/src/model/`, plus logs, plus a background run when the change needs the real app. When something needs a human eye, such as a look or a feel, build it and ask the human to check, listing exactly what to look at.
- To see a chrome change, run `just snapshot <path.png>` with the chrome flags (`--demo compact|peek|command|edit|space|agent|notice`, `--dark`, `--light`). It draws the chrome offscreen to a PNG, never shows a window or takes focus, and needs no permission. Show the human the PNG. Pages are placeholders, so it does not show web content.
- To check for stray dialogs or clipped and overlapping text, run `just bundle-shell` then `just visual-check`. It draws each welcome step from inside a background run, with no screen permission. See `docs/visual-checks.md`.
- If a task truly needs the desktop, stop and ask first. Say what you will do and for how long. A yes covers that one task only.

## Benchmarks

- After every change to agent tools, run `just bench-size`. It needs no model and takes seconds.
- When a change may alter what agents do, such as their number of turns, also run `just bench-gap`. It is four Sonnet runs, under $1.
- The full agentbench suite is for release benchmarks only: `just agentbench` on many tasks, several harnesses, Opus, or `--runs` above 1. Never run it unless the human asks for it by name. It is not for checking that something works, or that a change is faster or cheaper.
- Start at `bench/README.md`. The method is in `bench/docs/methodology.md`. Kept results go in `bench/baselines/`.

## Before you finish

Run `just ci`, or the same by hand:

```sh
cargo fmt --all -- --check
scripts/check/check-file-size.sh
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`cargo test` includes the perf budgets in `crates/tandem-ui-mac/tests/perf/`. If one fails, treat it as a regression. Don't raise the budget to make it pass. See `docs/performance.md`.

For a UI change, build it and ask the human to check. Name the items of [`docs/smoke-test.md`](docs/smoke-test.md) the change touches, or the whole list for a change to the shell, engine or session.

If you touched `tandem-codemode`, `tandem-v8`, `tandem-recipes` or `tandem-mcp/src/code`, also run `just check-v8`. If you touched `tandem-engine-cef` or `apps/tandem-shell`, also run `just check-cef`. If you touched `site/`, run `just check-site`. If you touched agent tools, run `just bench-size`.

## Docs

Short sentences. Sentence case headings. No em dashes.
