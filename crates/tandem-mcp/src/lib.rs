//! MCP server for tandem.
//!
//! Each connection on the Unix socket is one agent. The server gives it a fresh
//! [`AgentId`] and forwards tool calls to the broker. Agents that only speak stdio use the
//! `tandem-mcp-stdio` bridge, which pipes stdio to this socket.
//!
//! Tools live in [`server`]. The socket listener lives in [`serve_unix`].

pub mod server;

use std::path::Path;
use std::sync::Arc;

use rmcp::ServiceExt;
use tandem_broker::Broker;
use tokio::net::UnixListener;

pub use server::TandemServer;

/// Errors from the MCP listener.
#[derive(Debug, thiserror::Error)]
pub enum McpServeError {
    /// Binding or accepting on the socket failed.
    #[error("socket error at {path}: {source}")]
    Socket {
        /// Socket path.
        path: String,
        /// Underlying error.
        source: std::io::Error,
    },
}

/// Listens on `path` and serves one MCP session per connection, until the task is dropped.
///
/// A stale socket file at `path` is removed first.
///
/// # Errors
/// Returns [`McpServeError::Socket`] if the socket cannot be bound or accept fails.
pub async fn serve_unix(path: &Path, broker: Arc<Broker>) -> Result<(), McpServeError> {
    let socket_err = |source| McpServeError::Socket {
        path: path.display().to_string(),
        source,
    };
    if path.exists() {
        std::fs::remove_file(path).map_err(socket_err)?;
    }
    let listener = UnixListener::bind(path).map_err(socket_err)?;
    tracing::info!(path = %path.display(), "mcp listening");

    loop {
        let (stream, _) = listener.accept().await.map_err(socket_err)?;
        let server = TandemServer::new(Arc::clone(&broker));
        let agent = server.agent();
        tokio::spawn(async move {
            tracing::info!(%agent, "agent connected");
            match server.serve(stream).await {
                Ok(running) => {
                    if let Err(e) = running.waiting().await {
                        tracing::warn!(%agent, error = %e, "session task failed");
                    }
                }
                Err(e) => tracing::warn!(%agent, error = %e, "mcp handshake failed"),
            }
            tracing::info!(%agent, "agent disconnected");
        });
    }
}
