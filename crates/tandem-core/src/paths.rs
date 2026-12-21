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
    usual_socket_path()
}

/// The socket path to name in an agent's config: `None` when this process serves on the
/// usual one, which `tandem-mcp` finds by itself.
#[must_use]
pub fn own_socket_path() -> Option<PathBuf> {
    let path = default_socket_path();
    (path != usual_socket_path()).then_some(path)
}

/// The socket path when `$TANDEM_SOCKET` names no other.
fn usual_socket_path() -> PathBuf {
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

/// The temp folder for the replay videos of the profile at `profile`, under
/// `$TMPDIR`, which is per user and never backed up. Named by a hash of the profile's
/// path, so two tandems on two profiles never share it, and one tandem finds its own
/// again after a crash to empty it.
#[must_use]
pub fn replay_dir(profile: &Path) -> PathBuf {
    // FNV-1a: the same on every run and every build, unlike the std hasher.
    let hash = profile
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
        });
    std::env::temp_dir().join(format!("tandem-replay-{hash:016x}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_profile_has_its_own_replay_dir_in_temp() {
        let a = replay_dir(Path::new("/p/one"));
        assert_eq!(a, replay_dir(Path::new("/p/one")));
        assert_ne!(a, replay_dir(Path::new("/p/two")));
        assert!(a.starts_with(std::env::temp_dir()));
    }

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
