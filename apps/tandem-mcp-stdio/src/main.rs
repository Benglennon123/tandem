//! `tandem-mcp-stdio`: lets stdio-only MCP clients reach tandem.
//!
//! Configure it as the MCP server command in an agent. It connects to the tandem Unix
//! socket and copies bytes both ways. It does not parse MCP, so it never needs updating
//! when the protocol changes.

use std::path::PathBuf;

use anyhow::Context as _;
use clap::Parser;
use tokio::io::{self, AsyncWriteExt as _};
use tokio::net::UnixStream;

/// Stdio to Unix socket bridge for tandem's MCP server.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// Socket to connect to. Defaults to `$TANDEM_SOCKET` or a runtime dir path.
    #[arg(long)]
    socket: Option<PathBuf>,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let path = args
        .socket
        .unwrap_or_else(tandem_core::paths::default_socket_path);
    let stream = UnixStream::connect(&path)
        .await
        .with_context(|| format!("connecting to {} (is tandemd running?)", path.display()))?;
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
