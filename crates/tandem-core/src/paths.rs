//! Well-known local paths shared by the daemon and the stdio bridge.

use std::path::PathBuf;

/// Environment variable that overrides the broker socket path.
pub const SOCKET_ENV: &str = "TANDEM_SOCKET";

/// Default Unix socket path for the MCP server.
///
/// Order: `$TANDEM_SOCKET`, then `$XDG_RUNTIME_DIR/tandem.sock`, then the system temp dir.
#[must_use]
pub fn default_socket_path() -> PathBuf {
    if let Some(p) = std::env::var_os(SOCKET_ENV) {
        return PathBuf::from(p);
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    dir.join("tandem.sock")
}
