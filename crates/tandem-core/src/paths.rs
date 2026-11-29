//! Well-known local paths: the broker socket, the profile directory and the agent
//! downloads folder.

use std::path::{Path, PathBuf};

/// Environment variable that overrides the broker socket path.
pub const SOCKET_ENV: &str = "TANDEM_SOCKET";

/// Environment variable that overrides the profile directory.
pub const PROFILE_ENV: &str = "TANDEM_PROFILE";

/// Name of the folder inside a profile that holds files agents download.
pub const AGENT_DOWNLOADS_DIR: &str = "agent-downloads";

/// Environment variable that adds folders `upload_file` may read from, separated by `:`.
/// The agent benchmark sets it to its fixture files. The agent downloads folder is
/// always allowed besides these.
pub const UPLOAD_DIRS_ENV: &str = "TANDEM_UPLOAD_DIRS";

/// The folders named in `$TANDEM_UPLOAD_DIRS`, empty when it is not set.
#[must_use]
pub fn upload_dirs_from_env() -> Vec<PathBuf> {
    std::env::var_os(UPLOAD_DIRS_ENV)
        .map(|v| {
            std::env::split_paths(&v)
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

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

/// The folder agent downloads go to for the profile at `profile`. Never `~/Downloads`.
///
/// The broker reads downloads from here, and `upload_file` allows it by default, so a
/// file an agent downloaded can be uploaded again.
#[must_use]
pub fn agent_downloads_dir(profile: &Path) -> PathBuf {
    profile.join(AGENT_DOWNLOADS_DIR)
}

/// [`agent_downloads_dir`] for [`default_profile_dir`].
#[must_use]
pub fn default_agent_downloads_dir() -> PathBuf {
    agent_downloads_dir(&default_profile_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_downloads_live_inside_the_profile() {
        let profile = Path::new("/tmp/tandem-profile");
        let dir = agent_downloads_dir(profile);
        assert_eq!(dir, Path::new("/tmp/tandem-profile/agent-downloads"));
        assert!(dir.starts_with(profile));
    }

    #[test]
    fn agent_downloads_are_never_the_human_downloads_folder() {
        let dir = default_agent_downloads_dir();
        assert!(dir.ends_with(AGENT_DOWNLOADS_DIR));
        if let Some(home) = std::env::var_os("HOME") {
            assert_ne!(dir, PathBuf::from(home).join("Downloads"));
        }
    }
}
