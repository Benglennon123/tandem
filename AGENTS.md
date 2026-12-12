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
- `crates/tandem-adblock`: built-in ad and tracker blocking. EasyList and EasyPrivacy gzipped under `lists/`, compiled by `build.rs` into the app, and the rules. The engine reaches it only through the `RequestFilter` the app sets. `just adblock-lists` refreshes the lists. See `docs/adr/0048-built-in-ad-and-tracker-blocking.md`.
- `crates/tandem-broker`: all tab state and policy.
- `crates/tandem-mcp`: MCP tools, `execute` and `screenshot` (ADR 0031). Thin layer over the broker. `code/` holds the code mode API, where a new agent action goes.
- `crates/tandem-codemode`: runs agent-written JavaScript in a sandboxed V8 isolate, for code mode.
- `crates/tandem-v8`: the one V8 platform per process. Call its `init`, never V8's.
- `crates/tandem-recipes`: recipes, code mode scripts that worked, kept per site and replayed without the model. The format, the store, `locate` and the save rules. Behind `TANDEM_RECIPES=1`. See `docs/adr/0029-recipes-replay-a-task-without-the-model.md`.
- `crates/tandem-settings`: the settings file. New settings sections go here.
- `crates/tandem-history`: browsing history in SQLite, with frecency ranking.
- `crates/tandem-durable`: profile files that survive a crash, a forced quit or power loss. A new file in the profile is written and read through it. See `docs/adr/0055-the-humans-stuff-survives-any-exit.md`.
- `crates/tandem-picture-book`: the picture book, a picture of every page tandem has shown, kept on disk in the profile by address. The index, its size cap and privacy rules, and the folder. The shell shows a picture on any intent to go back to a page. Behind `TANDEM_PICTURE_BOOK`. See `docs/adr/0072-seen-frames-are-kept-on-disk.md`.
- `crates/tandem-connect`: connects agent apps to tandem. Finds T3 Code, Claude Code, Claude, Codex and Cursor, and adds or removes tandem in their MCP configs. `tandem-mcp setup` and the agents page's Connect an agent both use it. See `docs/adr/0079-connect-an-agent-in-the-app.md`.
- `crates/tandem-site-rules`: the human's site rules for agents, in SQLite. The broker tells agents a site's rules and lets them add one. See `docs/adr/0051-site-rules-for-agents.md`.
- `crates/tandem-tailors`: tailors, CSS and optional JavaScript the human keeps per site and tandem applies on every visit. The stored form, the store in the profile, review and approval, and the lint the review card shows. Plain data, no async, no engine. Which pages a tailor matches lives in `tandem_core::tailor`. See `docs/adr/0052-tailors-fit-a-site-to-you.md`.
- `crates/tandem-account`: the free, optional tandem account through WorkOS. PKCE sign-in in a tab, with the engine handing the `tandem://` redirect to the app, token refresh, the refresh token in the Keychain. No secret ever ships in the app. See `docs/adr/0063-a-tandem-account-through-workos.md`.
- `crates/tandem-import`: reads other browsers' bookmarks and history.
- `crates/tandem-extensions`: Chrome extensions from the Web Store. Installs, updates, and the files Chromium and tandem's helper extension read at launch. See `docs/adr/0047-extensions-run-in-alloy-tabs.md`.
- `crates/tandem-favicons`: site icons fetched before a first visit, cached by origin in the profile, and made to read on their tile.
- `crates/tandem-telemetry`: anonymous usage, error and crash reports. Every event is listed in `docs/telemetry.md`. A new event gets a row there, and never carries a URL, title, search, typed text or path.
- `crates/tandem-memory`: the memory a browser's process tree holds, by process role.
- `crates/tandem-energy`: the CPU energy, CPU time and wakeups of a browser's process tree, by process role. Pure counter math with tests, read through `proc_pid_rusage`.
- `crates/tandem-responsiveness`: how responsive tandem feels. Input lag, chrome actions to frame, main thread hangs and page INP go to its recorder from the engine and the chrome, and the shell keeps them a file per day. See the Responsiveness section of `docs/performance.md`.
- `crates/tandem-workspace-hack`: generated by `cargo hakari`, never edited by hand. It pins one feature set for every dependency, so `-p` and `--features` builds reuse the workspace build. Run `just hakari` after changing dependencies or features. `just ci` fails until you do. See `docs/adr/0038-one-feature-set-per-dependency.md`.
- `crates/tandem-ui-mac`: native macOS browser chrome (`model` is cross-platform plain data, `mac` is AppKit).
- `crates/tandem-passkeys`: WebAuthn passkeys through the macOS system manager.
- `crates/tandem-access`: the macOS permissions sites need through tandem (camera, microphone, location, Bluetooth and more), read and asked for up front.
- `apps/tandem-shell`: the visible browser app, plus the broker and MCP server on a background thread. `sandbox/` holds the library that starts Chromium's sandbox in each helper before any other code. Code in a helper cannot open files, connect or start programs. Run `just sandbox-check` after changing the helper, the bundle, signing or CEF. See `docs/adr/0075-chromiums-sandbox-is-on.md`.
- `apps/tandem-mcp-stdio`: builds `tandem-mcp`, the stdio-to-socket bridge and client setup CLI.
- `apps/tandem-memstat`: `just mem` reads a running tandem. `just mem-bench` compares browsers and opens windows, so the human runs it. `just mem-quick` compares tandem with variants of itself on local fixture pages, in the background, so agents may run it. `just responsiveness` reads the kept responsiveness, and `just responsiveness-bench` measures it in background launches, so agents may run it too. Its Chrome runs are for the human. `just mem-day` replays a sped-up day in the background and puts memory next to the reloads it cost, so agents may run it too. `just energy` compares energy with every window off screen, so agents may run it, and `just energy-now` reads a running tandem. `just web-bench` runs Speedometer, JetStream and MotionMark in tandem and Chrome with each window in front, so the human runs it. Agents may run only `just web-bench --check`, which launches hidden and whose numbers are not valid.
- `bench/`: the agent benchmark, kept apart so it can stand alone. `bench/runner` is its Rust crate, `tandem-agentbench`: the fixture server on 127.0.0.1, checks and the runner. `bench/tasks`, `bench/fixtures`, `bench/files` and `bench/size` hold its data, and `bench/baselines` the kept results. Start at `bench/README.md`. The method is in `bench/docs/methodology.md`. `bench/sites` holds the site compatibility suite, `just site-compat`. See `docs/site-compat.md`.
- `site/`: the public website, in Astro. It has its own `AGENTS.md`.
- `docs/adr/`: one record per significant decision.

## Crate boundaries

- The engine never depends on the broker. The broker never depends on the concrete engine.
- Only apps wire the CEF engine into the broker. Broker and MCP tests use a small recording engine of their own, in `tandem-broker/src/test_engine.rs` and `tandem-mcp/tests/support/`. It records calls and pretends to load nothing. Page behaviour is tested in the engine's pure modules and in a background run.
- MCP tools hold no state. Put logic in the broker and call it.
- New shared types go in `tandem-core` only if two or more crates need them.
- Add dependencies to `[workspace.dependencies]` in the root `Cargo.toml`, then use `foo.workspace = true` in the crate. Then run `just hakari`. A new crate also gets `tandem-workspace-hack.workspace = true`, which `just hakari` adds. A new dependency must be under a license `about.toml` accepts, or `just ci` fails. Never widen the list yourself. See `docs/licenses.md`. Run `just audit` after adding or bumping one. It checks the RustSec advisories and that the crate comes from crates.io. `just security` runs the whole security suite, which CI runs nightly. See `docs/security-checks.md`. Ignore an advisory in `deny.toml` only with its id and a reason.

## Structure and modules

There is no hard line limit. Code must stay easy to read and easy to change. Judge a file by what it does, not how long it is.

- One file owns one thing. Split by responsibility, not by convenience. If you can't name what a file owns in one short phrase, split it.
- A type or function has one reason to change. When a change touches unrelated parts of a file, those parts belong apart.
- Depend on traits at boundaries, not concrete types. New behaviour should arrive as a new type or module, not as another branch in an old `match`.
- Keep traits small. A caller should not have to implement or see methods it does not use.
- Length is a smell, not a rule. Past about 400 lines of non-test code, stop and ask whether the file still owns one thing. A long file that does is fine. A short one that does three things is not.
- To split, turn the file into a directory module (`foo/mod.rs` plus one file per part). Do it before you add the new part, not after.
- Reviewers flag a file that has grown a second responsibility, whatever its length.
- A new chrome feature gets its own module under `crates/tandem-ui-mac/src/mac/controller/`, with its views, its build function and its own `impl State` block. Don't grow `controller/mod.rs`.
- A new CEF handler gets its own file under `crates/tandem-engine-cef/src/embed/`. Register it in `embed/client.rs` only.
- Model logic stays in `crates/tandem-ui-mac/src/model/`, as plain data with unit tests, never in the AppKit layer.

## Errors

- Libraries: one `thiserror` enum per crate, named `<Crate>Error`. No `anyhow` in libraries.
- Apps: `anyhow::Result` with `.context(...)` on fallible calls.
- No `unwrap` or `expect` outside tests. Clippy enforces this.
- The engine returns `EngineError::Unsupported` for things it cannot do yet.

## Flags

- Every `TANDEM_*` variable is listed in `crates/tandem-core/src/flags.rs`, the source of truth. Add a new one there, read on-off ones with `Flag::is_on`, and run `just flags-doc` to write the tables in `docs/flags.md`. `cargo test` fails on a variable the list does not name, an entry nothing reads, or out of date tables. See `docs/adr/0056-one-list-of-flags.md`.
- Never change a flag's default without the human. A feature that ships loses its flag and its off path.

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
- Disk cleans itself. `just setup` installs a background job (`scripts/dev/auto-clean.sh`) that runs `scripts/dev/clean-stale.sh` every 15 minutes. It frees the `target/` of merged or long-idle worktrees, and when the disk drops below 60 GB free, the least recently built `target/` with no build running, until there is room. It never touches code, the main checkout or a running build. Build recipes and new worktrees also make room first when the disk is low. `just clean-stale` shows what it would free and whether the job is on. Log: `~/Library/Logs/tandem/clean-stale.log`.
- Never use desktop controls. That means no `osascript` or System Events, no simulated keys or clicks, no `cliclick`, no computer-use tools, no `screencapture`, and no focusing, moving, hiding or quitting windows or apps.
- You may run the real app without asking, as long as it launches in the background. Launch it through Launch Services without activating (`open -g`), with `TANDEM_LAUNCH_BACKGROUND=1` and a temp profile, socket and CEF cache passed by `--env`, as `scripts/dev/launch-test.sh` does. Reach it over MCP on that socket. Quit it with SIGTERM when you are done, never by killing it. Its window still shows in front of the human's work while it runs, so keep each run short.
- Never launch the app in a way that takes focus. That means no `just shell`, no `just chrome` and no plain `open`.
- `just launch-test` times and checks launches this way. Measure launch with it, not with a script of your own. See `docs/performance.md`.
- Verify UI changes with unit tests on the model in `crates/tandem-ui-mac/src/model/`, plus logs, plus a background run when the change needs the real app. When something needs a human eye, such as a look or a feel, build it and ask the human to check, listing exactly what to look at.
- To see a chrome change, run `just snapshot <path.png>` with the chrome flags (`--demo compact|peek|command|edit|space|agent|notice`, `--dark`, `--light`). It draws the chrome offscreen to a PNG, never shows a window or takes focus, and needs no permission. Show the human the PNG. Pages are placeholders, so it does not show web content.
- To check for stray dialogs or clipped and overlapping text, run `just bundle-shell` then `just visual-check`. It draws each welcome step from inside a background run, with no screen permission. See `docs/visual-checks.md`.
- If a task truly needs the desktop, stop and ask first. Say what you will do and for how long. A yes covers that one task only.

## Speed

The goal is the web feeling like a native Mac app, with less memory than other browsers. Fix speed and feel in tandem first. Patch CEF only when a measured limit sits inside CEF. Keep each patch small and behind a switch where possible and measure its speed and memory.

## Benchmarks

- After every change to agent tools, run `just bench-size`. It needs no model and takes seconds.
- When a change may alter what agents do, such as their number of turns, also run `just bench-gap`. It is four Sonnet runs, under $1.
- The full agentbench suite is for release benchmarks only: `just agentbench` on many tasks, several harnesses, Opus, or `--runs` above 1. Never run it unless the human asks for it by name. It is not for checking that something works, or that a change is faster or cheaper.
- `just bench-release` runs the pre-registered release benchmark, the only source of public cost claims. Never run it unless the human asks for it by name. Never change `bench/release/protocol.toml` after a run to make a claim pass. See `bench/docs/release.md`.
- Start at `bench/README.md`. The method is in `bench/docs/methodology.md`. Kept results go in `bench/baselines/`.
- Before you try an idea for agent tools, read `bench/experiments/`. If your change is measured and doesn't win, add an entry there. Keep the branch local and never push it. Only experiments that win reach GitHub.

## Merging

`main` needs the `ci` check and one approval from the human, the code owner. Open the pull request and hand it to the human. Never merge one yourself, and never bypass the ruleset with `gh pr merge --admin` or anything else, even though the account allows it. The `protect main` ruleset also blocks force pushes and direct pushes, and lets only the admin role bypass, when merging a pull request.

## Before you finish

Run `just ci`. It runs clippy and tests only on the crates your branch can affect: those you changed and every crate that depends on them, worked out by `scripts/check/changed-crates.py` against `origin/main`, uncommitted work included. A change to `Cargo.lock`, the toolchain or the workspace hack checks everything. Pull requests in CI do the same. Pushes to main check everything.

`just ci-all` checks every crate. Run it before a release, or by hand:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

If a test reads a file outside its own crate, add the path to `EXTRA` in `scripts/check/changed-crates.py`, or a change to that file won't run it.

`cargo test` includes the perf budgets in `crates/tandem-ui-mac/tests/perf/`. If one fails, treat it as a regression. Don't raise the budget to make it pass. See `docs/performance.md`.

CodeRabbit reviews a pull request only when asked, set up in `.coderabbit.yaml`. It takes several minutes, so don't wait on it for small changes. Ask for it with a `@coderabbitai review` comment on a bigger or riskier PR, such as one touching the engine, the broker, telemetry or the account. It requests changes when it finds a problem and approves once its comments are resolved. Read each comment, fix what is right, and reply briefly to what you leave and why.

For a UI change, build it and ask the human to check. Name the items of [`docs/smoke-test.md`](docs/smoke-test.md) the change touches, or the whole list for a change to the shell, engine or session.

After deleting or moving code, run `just dead-code`. It asks the linker which workspace functions nothing reachable from `main` calls, and sorts them into dead, tests only and dev tools only. Delete what it finds, or add it to `scripts/check/dead-code-keep.txt` with the reason.

If you touched `tandem-codemode`, `tandem-v8`, `tandem-recipes` or `tandem-mcp/src/code`, also run `just check-v8`. If you touched `tandem-engine-cef` or `apps/tandem-shell`, also run `just check-cef`. If you touched `site/`, run `just check-site`. If you touched agent tools, run `just bench-size`.

## Docs

Short sentences. Sentence case headings. No em dashes.
