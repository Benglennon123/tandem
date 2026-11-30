# 0037. One feature set per dependency

- Status: accepted
- Date: 2026-11-30

## Context

Agents work in many worktrees at once, and each has its own `target/`. A new one clones the main checkout's build (`scripts/seed-target.sh`), so shared output costs no disk. Disk still filled up.

Cargo works out each dependency's features per command. `cargo test -p tandem-ui-mac`, `cargo clippy -p tandem-mcp --features code-mode` and `cargo build -p tandem-agentbench` each picked a different set, so each built its own copy of serde, syn, tokio and the crates above them. One worktree held 9 copies of serde and 14 builds of `tandem_core`. The main checkout builds only the `--workspace` set, so every other copy was compiled fresh in every worktree and shared nothing.

Cargo can unify features across a workspace with `resolver.feature-unification = "workspace"`, but it is still nightly only in 1.99.

## Decision

- `crates/tandem-workspace-hack` pins one feature set for every dependency. `cargo hakari` generates it from `.config/hakari.toml`, and every workspace crate depends on it. Nobody edits it by hand.
- `just hakari` regenerates it. `just ci` runs `just hakari-check`, which fails when it is out of date.
- `just warm-base` also builds the feature variants the checks and benchmarks use, so worktrees clone them too.
- The background clean (`scripts/clean-stale.sh`) drops `target/debug/incremental` from any worktree that has not built for an hour. Incremental state is never shared between worktrees.

Drop the crate once Cargo's workspace feature unification is stable.

## Consequences

The same seven commands an agent worktree runs, built from an empty `target/`:

| | Before | After |
| --- | --- | --- |
| Size of `target/` | 5.3 GB | 3.6 GB |
| Build time | 207 s | 78 s |
| Library builds (`.rlib`) | 428 | 285 |
| Copies of serde | 6 | 1 |
| `cargo test -p tandem-ui-mac` after the workspace build | 31 s | 0 s |

Changing a dependency or a crate's features now takes `just hakari` as well. Every dependency is built with the union of its features, so a crate can come to rely on a feature only another crate asks for. It would then fail to build outside this workspace. tandem publishes no crates, so that costs nothing.
