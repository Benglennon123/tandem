//! MCP server for tandem.
//!
//! Each connection on the Unix socket is one agent. The server gives it a fresh
//! [`AgentId`] and forwards tool calls to the broker. Agents that only speak stdio use the
//! `tandem-mcp-stdio` bridge, which pipes stdio to this socket.
//!
//! Agents drive tandem with one tool, `execute`, which runs their JavaScript against the
//! `tandem` API. See [`code`]. The only other tool is `screenshot`, in [`screenshot`],
//! because a script cannot show the model an image. With recipes on there are also
//! `list_recipes`, `run_recipe` and `save_recipe`. See ADR 0031.
//!
//! `execute` and the recipe tools need V8, so they are built only with the `code-mode`
//! feature. The app always turns it on. Without it the crate still builds and tests the
//! API mapping in [`code::api`], and the server offers only `screenshot`.
//!
//! The connection handler lives in [`server`] and the socket listener in [`serve_unix`].
//! Only one server may own a socket path. [`server_running`] tells a second process to
//! stand down.

pub mod code;
pub mod screenshot;
pub mod server;

use std::os::unix::fs::PermissionsExt as _;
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
    /// Another tandem process already serves MCP on this socket.
    #[error("another tandem is already serving mcp at {0}")]
    AlreadyRunning(String),
}

/// Whether a live MCP server answers on `path`.
///
/// A socket file with nothing listening is stale and returns `false`.
#[must_use]
pub fn server_running(path: &Path) -> bool {
    std::os::unix::net::UnixStream::connect(path).is_ok()
}

/// Listens on `path` and serves one MCP session per connection, until the task is dropped.
///
/// Creates the parent directory if needed, readable only by the current user. A stale
/// socket file at `path` is removed first. A live one is left alone.
///
/// # Errors
/// Returns [`McpServeError::AlreadyRunning`] if another server answers on `path`, and
/// [`McpServeError::Socket`] if the socket cannot be bound or accept fails.
pub async fn serve_unix(path: &Path, broker: Arc<Broker>) -> Result<(), McpServeError> {
    serve_unix_then(path, broker, || {}).await
}

/// Like [`serve_unix`], and runs `on_listening` once the socket is bound, when agents
/// can connect. The shell times its launch with it.
///
/// # Errors
/// As [`serve_unix`].
pub async fn serve_unix_then(
    path: &Path,
    broker: Arc<Broker>,
    on_listening: impl FnOnce(),
) -> Result<(), McpServeError> {
    let socket_err = |source| McpServeError::Socket {
        path: path.display().to_string(),
        source,
    };
    if server_running(path) {
        return Err(McpServeError::AlreadyRunning(path.display().to_string()));
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty())
        && !dir.exists()
    {
        std::fs::create_dir_all(dir).map_err(socket_err)?;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(socket_err)?;
    }
    if path.exists() {
        std::fs::remove_file(path).map_err(socket_err)?;
    }
    let listener = UnixListener::bind(path).map_err(socket_err)?;
    // Any local process that can open the socket can drive the browser. Keep it to us.
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(socket_err)?;
    tracing::info!(path = %path.display(), "mcp listening");
    on_listening();

    loop {
        let (stream, _) = listener.accept().await.map_err(socket_err)?;
        let server = TandemServer::new(Arc::clone(&broker));
        let agent = server.agent();
        let names = Arc::clone(&broker);
        tokio::spawn(async move {
            tracing::info!(%agent, "agent connected");
            match server.serve(stream).await {
                Ok(running) => {
                    // Prompts from this agent's pages name it, as its client introduced itself.
                    if let Some(peer) = running.peer_info() {
                        let client = &peer.client_info;
                        let name = client.title.clone().unwrap_or_else(|| client.name.clone());
                        tracing::info!(%agent, %name, "agent named");
                        names.set_agent_name(agent, name);
                    }
                    if let Err(e) = running.waiting().await {
                        tracing::warn!(%agent, error = %e, "session task failed");
                    }
                }
                Err(e) => tracing::warn!(%agent, error = %e, "mcp handshake failed"),
            }
            tracing::info!(%agent, "agent disconnected");
            // Tabs it took from the human go back to them.
            names.agent_gone(agent);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tandem_session::SessionStore;

    fn broker() -> Arc<Broker> {
        Arc::new(Broker::new(Arc::new(SessionStore::new())))
    }

    #[tokio::test]
    async fn live_socket_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tandem.sock");
        let _live = std::os::unix::net::UnixListener::bind(&path).unwrap();
        assert!(server_running(&path));
        let err = serve_unix(&path, broker()).await.unwrap_err();
        assert!(matches!(err, McpServeError::AlreadyRunning(_)));
        assert!(path.exists());
    }

    #[tokio::test]
    async fn stale_socket_is_replaced_and_dir_is_private() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/tandem.sock");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        drop(std::os::unix::net::UnixListener::bind(&path).unwrap());
        assert!(path.exists());
        assert!(!server_running(&path));

        let task = tokio::spawn({
            let path = path.clone();
            async move { serve_unix(&path, broker()).await }
        });
        for _ in 0..100 {
            if server_running(&path) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(server_running(&path));
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        task.abort();
    }

    #[tokio::test]
    async fn missing_parent_dir_is_created_private() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fresh/tandem.sock");
        let task = tokio::spawn({
            let path = path.clone();
            async move { serve_unix(&path, broker()).await }
        });
        for _ in 0..100 {
            if server_running(&path) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let mode = std::fs::metadata(path.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700);
        task.abort();
    }
}
