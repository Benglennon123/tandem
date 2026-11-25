//! Well-known local paths: the broker socket and the profile directory.

use std::path::PathBuf;

/// Environment variable that overrides the broker socket path.
pub const SOCKET_ENV: &str = "TANDEM_SOCKET";

/// Environment variable that overrides the profile directory.
pub const PROFILE_ENV: &str = "TANDEM_PROFILE";

/// Default profile directory. Holds persistent session state such as cookies.
///
/// Order: `$TANDEM_PROFILE`, then `$XDG_DATA_HOME/tandem`, then `$HOME/.local/share/tandem`,
/// then `tandem` in the system temp dir.
#[must_use]
pub fn default_profile_dir() -> PathBuf {
    if let Some(p) = std::env::var_os(PROFILE_ENV) {
        return PathBuf::from(p);
    }
    if let Some(p) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(p).join("tandem");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".local/share/tandem");
    }
    std::env::temp_dir().join("tandem")
}

/// Default Unix socket path for the MCP server.
///
/// Order: `$TANDEM_SOCKET`, then on macOS
/// `~/Library/Application Support/tandem/tandem.sock`, then `$XDG_RUNTIME_DIR/tandem.sock`,
/// then the system temp dir. The macOS path is stable across logins, so agent configs and
/// the stdio bridge can rely on it. macOS gives `$TMPDIR` a random name per user.
#[must_use]
pub fn default_socket_path() -> PathBuf {
    if let Some(p) = std::env::var_os(SOCKET_ENV) {
        return PathBuf::from(p);
    }
    if cfg!(target_os = "macos")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join("Library/Application Support/tandem/tandem.sock");
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    dir.join("tandem.sock")
}
