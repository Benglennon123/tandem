//! Hosts the broker and the MCP server inside the browser process.
//!
//! The browser and the MCP server are one process, so agents can reach tandem exactly
//! while the browser is open. CEF owns the main thread, so the broker and the MCP
//! server run on their own thread with a multi-threaded tokio runtime. CEF pages post
//! their work to the UI thread themselves.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;
use tandem_broker::Broker;
use tandem_engine_cef::CefEngine;
use tandem_engine_lite::LiteEngine;
use tandem_session::SessionStore;

/// The MCP socket this process will own.
pub(crate) fn socket_path() -> PathBuf {
    tandem_core::paths::default_socket_path()
}

/// Fails if another tandem already serves MCP on `socket`.
///
/// Call before CEF starts, so a second launch exits instead of opening a second browser
/// that agents cannot reach.
pub(crate) fn ensure_single_instance(socket: &Path) -> anyhow::Result<()> {
    if tandem_mcp::server_running(socket) {
        anyhow::bail!(
            "tandem is already running and serving agents at {}",
            socket.display()
        );
    }
    Ok(())
}

/// Opens the shared session store from the profile, or an in-memory one if that fails.
///
/// The chrome and the broker share it. Private windows take their sessions from it
/// too, and those never reach the broker.
pub(crate) fn sessions() -> Arc<SessionStore> {
    let profile = tandem_core::paths::default_profile_dir();
    match SessionStore::open(&profile) {
        Ok(store) => Arc::new(store),
        Err(error) => {
            tracing::warn!(%error, profile = %profile.display(), "cookies will not persist");
            Arc::new(SessionStore::new())
        }
    }
}

/// Starts the broker and the MCP server on a background thread. Does not block.
///
/// Call once from CEF's ready hook. `on_broker` gets the broker as soon as it exists,
/// so the chrome can report takeover and hand back. If the server cannot start, the
/// browser keeps running and the error is logged.
pub(crate) fn start(
    cef: CefEngine,
    socket: PathBuf,
    sessions: Arc<SessionStore>,
    on_broker: impl FnOnce(Arc<Broker>) + Send + 'static,
) {
    let spawned = std::thread::Builder::new()
        .name("tandem-mcp".to_owned())
        .spawn(move || {
            if let Err(error) = serve(cef, &socket, sessions, on_broker) {
                crate::launch::mcp_failed();
                tracing::error!(
                    error = %format!("{error:#}"),
                    "agents cannot connect. the mcp server stopped"
                );
            }
        });
    if let Err(error) = spawned {
        crate::launch::mcp_failed();
        tracing::error!(%error, "could not spawn the mcp thread");
    }
}

fn serve(
    cef: CefEngine,
    socket: &Path,
    sessions: Arc<SessionStore>,
    on_broker: impl FnOnce(Arc<Broker>),
) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .thread_name("tandem-mcp-worker")
        .enable_all()
        .build()
        .context("building the mcp runtime")?;
    rt.block_on(async {
        let broker = Arc::new(
            Broker::new(Arc::clone(&sessions))
                .with_backend(Arc::new(LiteEngine::new(sessions)))
                .with_backend(Arc::new(cef)),
        );
        on_broker(Arc::clone(&broker));
        tandem_mcp::serve_unix_then(socket, broker, crate::launch::mcp_ready)
            .await
            .context("mcp server")
    })
}

/// Removes the socket file on exit, so the bridge sees tandem is gone at once.
///
/// Only call when this process started the server.
pub(crate) fn cleanup(socket: &Path) {
    if let Err(error) = std::fs::remove_file(socket)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, socket = %socket.display(), "could not remove the mcp socket");
    }
}
