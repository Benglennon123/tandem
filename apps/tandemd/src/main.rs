//! `tandemd`: the headless tandem daemon.
//!
//! Runs the broker with the light engine and serves MCP on a Unix socket. No CEF, so it
//! builds fast and runs anywhere. This is the target for the first milestone. The shell
//! will host the same broker in-process once CEF lands.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context as _;
use clap::Parser;
use tandem_broker::Broker;
use tandem_engine_lite::LiteEngine;
use tandem_session::SessionStore;
use tracing_subscriber::EnvFilter;

/// Headless tandem daemon.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// Unix socket to serve MCP on. Defaults to `$TANDEM_SOCKET` or a runtime dir path.
    #[arg(long)]
    socket: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_writer(std::io::stderr)
        .init();

    let args = Args::parse();
    let socket = args
        .socket
        .unwrap_or_else(tandem_core::paths::default_socket_path);

    if let Err(error) = tandem_memory::spawn_logger(std::time::Duration::from_secs(60)) {
        tracing::warn!(%error, "memory will not be logged");
    }

    let sessions = Arc::new(SessionStore::new());
    let broker = Arc::new(
        Broker::new(Arc::clone(&sessions)).with_backend(Arc::new(LiteEngine::new(sessions))),
    );

    tokio::select! {
        res = tandem_mcp::serve_unix(&socket, broker) => res.context("mcp server stopped")?,
        _ = tokio::signal::ctrl_c() => tracing::info!("shutting down"),
    }
    let _ = std::fs::remove_file(&socket);
    Ok(())
}
