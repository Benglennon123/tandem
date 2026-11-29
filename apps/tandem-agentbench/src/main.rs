//! `tandem-agentbench`: the agent benchmark's command line.
//!
//! `serve` starts the fixture server on `127.0.0.1`. `tasks` checks every task file and
//! lists them. The runner and its model driver come later, see `docs/benchmarks.md`.

use std::io::Write as _;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context as _;
use clap::{Parser, Subcommand};
use tandem_agentbench::server::{self, AppState};
use tandem_agentbench::task;
use tracing_subscriber::EnvFilter;

/// The tandem agent benchmark.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Serve the fixture sites on 127.0.0.1.
    Serve {
        /// Port to listen on. 0 picks a free one.
        #[arg(long, default_value_t = server::DEFAULT_PORT)]
        port: u16,
        /// Task directory. Defaults to the crate's `tasks/`.
        #[arg(long)]
        tasks: Option<PathBuf>,
    },
    /// Check every task file and list the tasks.
    Tasks {
        /// Task directory. Defaults to the crate's `tasks/`.
        #[arg(long)]
        tasks: Option<PathBuf>,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_writer(std::io::stderr)
        .init();

    match Args::parse().command {
        Command::Serve { port, tasks } => {
            let dir = tasks.unwrap_or_else(|| tandem_agentbench::crate_dir().join("tasks"));
            let tasks = task::load_dir(&dir).context("loading tasks")?;
            let state = Arc::new(AppState::from_crate(tasks));
            let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
            tracing::info!(url = %format!("http://{addr}/"), "open this for the task list");
            tokio::select! {
                res = server::serve(addr, state) => res.context("fixture server stopped")?,
                _ = tokio::signal::ctrl_c() => tracing::info!("shutting down"),
            }
        }
        Command::Tasks { tasks } => {
            let dir = tasks.unwrap_or_else(|| tandem_agentbench::crate_dir().join("tasks"));
            let tasks = task::load_dir(&dir).context("loading tasks")?;
            let mut out = std::io::stdout().lock();
            for task in &tasks {
                writeln!(
                    out,
                    "{:<22} {:<4} {}",
                    task.id,
                    task.max_steps,
                    task.tags.join(",")
                )
                .context("writing the task list")?;
            }
            writeln!(out, "{} tasks", tasks.len()).context("writing the task list")?;
        }
    }
    Ok(())
}
