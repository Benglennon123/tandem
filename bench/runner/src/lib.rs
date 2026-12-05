//! `tandem-agentbench`: the local agent benchmark.
//!
//! Owns the fixture server, the task files, check evaluation and the runner. The server
//! hosts small sites on `127.0.0.1` under `/r/<run>/`, records what an agent did per run,
//! and lets a check read that record instead of the page. The runner drives an agent
//! through each harness's MCP tools. Nothing here knows about a tandem engine: tasks only
//! assume a browser driven through tools. See `bench/docs/methodology.md`.

pub mod check;
pub mod error;
pub mod run;
pub mod server;
pub mod sites;
pub mod size;
pub mod state;
pub mod task;

pub use check::{Check, Outcome, Verdict};
pub use error::AgentbenchError;
pub use state::{RunId, RunStore};
pub use task::Task;

use std::path::PathBuf;

/// The benchmark's directory, `bench/`, one above this crate, where `fixtures/`, `tasks/`,
/// `files/`, `size/` and `baselines/` live.
pub fn bench_dir() -> PathBuf {
    let runner = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    runner.parent().map(PathBuf::from).unwrap_or(runner)
}
