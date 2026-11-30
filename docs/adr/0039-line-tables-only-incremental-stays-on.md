# 0039. Line tables only for our crates, incremental stays on

- Status: accepted
- Date: 2026-11-30

## Context

After ADR 0038, the output a worktree does not share with the main checkout's build is mostly two things. One is `target/debug/incremental`, which is never cloned. The other is our own crates' object files, which carried full debug info. Dependencies already build with `debug = false`.

We measured two ways to shrink them:

- A. Incremental off, with `CARGO_INCREMENTAL=0`.
- B. `debug = "line-tables-only"` for our crates.

## Method

Each build started from an empty `CARGO_TARGET_DIR` with `TANDEM_NO_SEED=1`, one at a time, on a 12-core Mac. Other work kept the load average near 10, so treat timings as within about 10 percent. Every run used the seven commands from ADR 0038:

- `cargo clippy --workspace --all-targets`
- `cargo test --workspace --no-run`
- `cargo test -p tandem-ui-mac --no-run`
- `cargo test -p tandem-broker --no-run`
- `cargo clippy -p tandem-mcp --features code-mode --all-targets`
- `cargo clippy -p tandem-v8 -p tandem-codemode --features tandem-codemode/v8 --all-targets`
- `cargo build -p tandem-agentbench`

Then came the edit loop, which is what incremental is for. We changed one function body in `tandem-broker` and in `tandem-ui-mac`, then timed `cargo test -p <crate> --no-run` and `cargo clippy --workspace --all-targets`. We also added a public function to `tandem-core`, then timed `cargo test --workspace --no-run` and the same clippy. Each edit ran twice, and the tables give the mean.

## Results

The seven commands from empty:

| | Baseline | A: incremental off | B: line tables | A and B |
| --- | --- | --- | --- | --- |
| Size of `target/` | 3.7 GB | 2.2 GB | 3.2 GB | 2.0 GB |
| `debug/deps` | 2.1 GB | 1.8 GB | 1.7 GB | 1.6 GB |
| `debug/incremental` | 1.9 GB | 0 | 1.5 GB | 0 |
| Build time | 65 s | 73 s | 65 s | 64 s |
| Size after the edit loop | 4.1 to 4.6 GB | 2.3 GB | 3.6 GB | 2.0 GB |

`deps` and `incremental` add up to more than the total, because rustc hard-links object files between them.

The edit loop, after one change:

| Edit, then command | Incremental on | Incremental off |
| --- | --- | --- |
| `tandem-broker` body, `test -p tandem-broker` | 0.7 s | 1.1 s |
| `tandem-broker` body, `clippy --workspace` | 0.7 s | 0.8 s |
| `tandem-ui-mac` body, `test -p tandem-ui-mac` | 1.7 s | 3.9 s |
| `tandem-ui-mac` body, `clippy --workspace` | 1.2 s | 2.5 s |
| `tandem-core` public item, `test --workspace` | 3.0 s | 6.1 s |
| `tandem-core` public item, `clippy --workspace` | 1.7 s | 3.1 s |

B left the edit loop where it was, within 0.2 s on every step.

## Decision

- Our crates build with `debug = "line-tables-only"` in the dev profile. That covers `cargo test` too. Backtraces and panics keep file and line. A debugger can still break and step by line, but it cannot show local variables. For a session that needs them, build with `CARGO_PROFILE_DEV_DEBUG=full`.
- Incremental stays on. Turning it off saves 1.5 to 2.3 GB per worktree, but it doubles the edit loop on our larger crates. Agents run that loop far more often than they build from empty. The background clean (ADR 0038) already drops incremental state from a worktree that has not built for an hour, so that disk comes back once work stops.

## Consequences

Each worktree's build is about 0.5 GB smaller, at no cost in time. The first build of the main checkout after this change recompiles our crates once. Dependencies keep their output, because their profile did not change.

If disk gets tight again with many worktrees busy at once, `CARGO_INCREMENTAL=0` for agent worktrees is the next lever. It costs about 2 to 3 s per edit on `tandem-ui-mac` and on changes to `tandem-core`.
