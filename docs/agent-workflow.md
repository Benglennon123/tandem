# Agent workflow

Detail behind the rules in [`AGENTS.md`](../AGENTS.md). Read the section you need when the task calls for it.

## Dependencies

Add dependencies to `[workspace.dependencies]` in the root `Cargo.toml`, then use `foo.workspace = true` in the crate. Then run `just hakari`. A new crate also gets `tandem-workspace-hack.workspace = true`, which `just hakari` adds.

A new dependency must be under a license `about.toml` accepts, or `just ci` fails. Never widen the list yourself. See `docs/licenses.md`.

Run `just audit` after adding or bumping one. It checks the RustSec advisories and that the crate comes from crates.io. `just security` runs the whole security suite, which CI runs nightly. See `docs/security-checks.md`. Ignore an advisory in `deny.toml` only with its id and a reason.

## Worktrees and builds

Each checkout runs on its own profile and socket (`scripts/dev/dev-env.sh`), so builds from different worktrees run side by side and never touch the human's everyday tandem. `TANDEM_DEV_SHARED=1` opts back into the shared defaults.

Every worktree has its own `target/`. A new one starts from the main checkout's build (`scripts/dev/seed-target.sh`): an APFS clone, with unchanged files given the base's timestamps, so only crates you change and their dependents compile. CMake caches that belong to another checkout are dropped, since CMake refuses to use them. Run `just setup` once per clone of the repo to enable the hook that does this. Build recipes in the justfile seed too. `just setup` also installs a background job (`scripts/dev/auto-warm.sh`) that rebuilds the base after each pull in the main checkout, and checks every 15 minutes. It runs under launchd, so the build survives whatever ran the pull exiting. `just warm-base` does it by hand. Log: `~/Library/Logs/tandem/warm-base.log`.

Disk cleans itself. `just setup` installs a background job (`scripts/dev/auto-clean.sh`) that runs `scripts/dev/clean-stale.sh` every 15 minutes. It frees the `target/` of merged or long-idle worktrees, and when the disk drops below 60 GB free, the least recently built `target/` with no build running, until there is room. It never touches code, the main checkout or a running build. Build recipes and new worktrees also make room first when the disk is low. `just clean-stale` shows what it would free and whether the job is on. Log: `~/Library/Logs/tandem/clean-stale.log`.

## Running the app in the background

Launch it through Launch Services without activating (`open -g`), with `TANDEM_LAUNCH_BACKGROUND=1` and a temp profile, socket and CEF cache passed by `--env`, as `scripts/dev/launch-test.sh` does. Reach it over MCP on that socket. Quit it with SIGTERM when you are done, never by killing it. Its window still shows in front of the human's work while it runs, so keep each run short.

`just launch-test` times and checks launches this way. Measure launch with it, not with a script of your own. See `docs/performance.md`.

## Seeing UI changes

- `just snapshot <path.png>` draws the chrome offscreen to a PNG with the chrome flags (`--demo compact|peek|command|edit|space|agent|notice|hold-left|hold-right|tab-card`, `--dark`, `--light`). It never shows a window or takes focus, and needs no permission. Pages are placeholders, so it does not show web content.
- `just bundle-shell` then `just visual-check` checks for stray dialogs or clipped and overlapping text. It draws each welcome step from inside a background run, with no screen permission. See `docs/visual-checks.md`.
- To show images in a pull request, run `scripts/dev/pr-assets.sh <name> <image>...` and paste the lines it prints. It pushes them to a `pr-assets/` branch with Vercel deploys turned off. Don't make that branch by hand: Vercel fails on a branch with no `site/` folder.
- Every image you read stays in context for the rest of the session. Crop to the part you need and read as few as you can.

## Benchmarks

- `just bench-size` needs no model and takes seconds.
- `just bench-gap` is four Sonnet runs, under $1.
- The full agentbench suite means `just agentbench` on many tasks, several harnesses, Opus, or `--runs` above 1.
- `just bench-release` runs the pre-registered release benchmark, the only source of public cost claims. Never change `bench/release/protocol.toml` after a run to make a claim pass. See `bench/docs/release.md`.
- Start at `bench/README.md`. The method is in `bench/docs/methodology.md`. Kept results go in `bench/baselines/`.
- Before you try an idea for agent tools, read `bench/experiments/`. If your change is measured and doesn't win, add an entry there.

## Checks

`just ci` works out the crates your branch can affect with `scripts/check/changed-crates.py` against `origin/main`, uncommitted work included. A change to `Cargo.lock`, the toolchain or the workspace hack checks everything. Pull requests in CI do the same. Pushes to main check everything.

`just ci-all` checks every crate. Run it before a release, or by hand:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

If a test reads a file outside its own crate, add the path to `EXTRA` in `scripts/check/changed-crates.py`, or a change to that file won't run it.

`just dead-code` asks the linker which workspace functions nothing reachable from `main` calls, and sorts them into dead, tests only and dev tools only. Delete what it finds, or add it to `scripts/check/dead-code-keep.txt` with the reason.

## CodeRabbit

CodeRabbit reviews a pull request only when asked, set up in `.coderabbit.yaml`. It takes several minutes, so don't wait on it for small changes. Ask for it with a `@coderabbitai review` comment on a bigger or riskier PR, such as one touching the engine, the broker, telemetry or the account. It requests changes when it finds a problem and approves once its comments are resolved. Read each comment, fix what is right, and reply briefly to what you leave and why.

## Token audit

`scripts/dev/token-audit.py` scans the last 14 days of Claude Code sessions on this repo and prints where the tokens went: cache reads, writes and output, context size per call, and tool result sizes. Most cost is turns times context, so short sessions and batched calls matter more than small outputs.
