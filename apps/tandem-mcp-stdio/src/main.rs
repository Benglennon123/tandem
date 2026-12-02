//! `tandem-mcp`: the one command agents run to reach tandem.
//!
//! It ships inside the app bundle at `Contents/MacOS/tandem-mcp`. With no subcommand it
//! is a stdio MCP server for the agent: it connects to the socket the tandem app serves,
//! starting the app first if it is not running, and copies bytes both ways. It does not
//! parse MCP, so it never needs updating when the protocol changes.
//!
//! `tandem-mcp setup <client>` points an agent tool's MCP config at this command.
//! `tandem-mcp recipes` lists, shows, approves and deletes recipes, for the human.
//! `tandem-mcp tailors` does the same for tailors.

mod launch;
mod recipes;
mod setup;
mod tailors;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context as _;
use clap::{Parser, Subcommand};
use tokio::io::{self, AsyncWriteExt as _};
use tracing_subscriber::EnvFilter;

/// Connects agents to the tandem browser over MCP.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// Socket to connect to. Defaults to `$TANDEM_SOCKET` or the platform default.
    #[arg(long, global = true)]
    socket: Option<PathBuf>,

    /// Fail instead of starting the tandem app when it is not running.
    #[arg(long)]
    no_launch: bool,

    /// Seconds to wait for the app to start serving agents.
    #[arg(long, default_value_t = 30)]
    launch_timeout: u64,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Add tandem to an agent tool's MCP config.
    Setup {
        /// The tool to configure.
        client: setup::Client,
    },
    /// List, read, approve or delete recipes. See `docs/adr/0029-recipes-replay-a-task-without-the-model.md`.
    Recipes {
        #[command(subcommand)]
        action: recipes::Action,
    },
    /// List, read, approve or delete tailors. See `docs/adr/0050-tailors-fit-a-site-to-you.md`.
    Tailors {
        #[command(subcommand)]
        action: tailors::Action,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    // Stdout carries MCP in bridge mode. Logs go to stderr, which MCP clients keep.
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_writer(std::io::stderr)
        .with_target(false)
        .init();

    let args = Args::parse();
    match args.command {
        Some(Command::Setup { client }) => setup::run(client, args.socket.as_deref()),
        Some(Command::Recipes { action }) => {
            recipes::run(action, &tandem_core::paths::default_profile_dir())
        }
        Some(Command::Tailors { action }) => {
            tailors::run(action, &tandem_core::paths::default_profile_dir())
        }
        None => {
            let path = args
                .socket
                .unwrap_or_else(tandem_core::paths::default_socket_path);
            let timeout = Duration::from_secs(args.launch_timeout);
            bridge(&path, !args.no_launch, timeout).await
        }
    }
}

/// Copies stdio to the socket and back until either side closes.
async fn bridge(path: &std::path::Path, launch: bool, timeout: Duration) -> anyhow::Result<()> {
    let stream = launch::connect(path, launch, timeout).await?;
    let (mut sock_rd, mut sock_wr) = stream.into_split();

    let upstream = async {
        io::copy(&mut io::stdin(), &mut sock_wr).await?;
        sock_wr.shutdown().await
    };
    let downstream = async {
        let mut stdout = io::stdout();
        io::copy(&mut sock_rd, &mut stdout).await?;
        stdout.flush().await
    };

    // Whichever side closes first ends the session.
    tokio::select! {
        r = upstream => r.context("stdin to socket")?,
        r = downstream => r.context("socket to stdout")?,
    }
    Ok(())
}
