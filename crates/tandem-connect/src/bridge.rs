//! The `tandem-mcp` command an agent's config names, and whether it will still be
//! there tomorrow.

use std::path::{Path, PathBuf};

/// Name of the command inside the app, beside the app's own executable.
const COMMAND: &str = "tandem-mcp";

/// Why this tandem cannot be named in a config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BridgeProblem {
    /// It runs from a read-only volume: its disk image, or the copy macOS runs of an
    /// app opened straight from Downloads. The path is gone once it quits or ejects.
    #[error(
        "tandem is running from a temporary place, such as its disk image. Drag it to Applications, open it from there, then connect"
    )]
    Temporary,
    /// The command is not where it should be: the app moved while it ran, or is a
    /// build without it.
    #[error(
        "tandem-mcp is not beside this app. If you moved tandem, quit and reopen it, then connect"
    )]
    Missing,
}

/// The command an agent runs to reach this tandem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bridge {
    command: PathBuf,
    args: Vec<String>,
}

impl Bridge {
    /// The command inside the app this process runs from. `socket` is where this app
    /// serves agents, when that is not the usual place.
    pub fn of_this_app(socket: Option<&Path>) -> Result<Self, BridgeProblem> {
        let exe = this_exe()?;
        let dir = exe.parent().ok_or(BridgeProblem::Missing)?;
        Self::at(dir.join(COMMAND), socket)
    }

    /// This process itself, when it is the command.
    pub fn this_command(socket: Option<&Path>) -> Result<Self, BridgeProblem> {
        Self::at(this_exe()?, socket)
    }

    /// The command at `command`, if it is there and will stay there.
    pub fn at(command: PathBuf, socket: Option<&Path>) -> Result<Self, BridgeProblem> {
        if !command.is_file() {
            return Err(BridgeProblem::Missing);
        }
        if on_read_only_volume(&command) {
            return Err(BridgeProblem::Temporary);
        }
        let args = socket
            .map(|s| vec!["--socket".to_owned(), s.display().to_string()])
            .unwrap_or_default();
        Ok(Self { command, args })
    }

    /// The command's path.
    #[must_use]
    pub fn command(&self) -> &Path {
        &self.command
    }

    /// Its arguments.
    #[must_use]
    pub fn args(&self) -> &[String] {
        &self.args
    }
}

fn this_exe() -> Result<PathBuf, BridgeProblem> {
    std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|_| BridgeProblem::Missing)
}

/// True for a disk image, and for the read-only mount macOS runs a quarantined app
/// from.
fn on_read_only_volume(path: &Path) -> bool {
    rustix::fs::statvfs(path)
        .is_ok_and(|s| s.f_flag.contains(rustix::fs::StatVfsMountFlags::RDONLY))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_command_is_a_problem() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join(COMMAND);
        assert_eq!(Bridge::at(gone, None), Err(BridgeProblem::Missing));
    }

    #[test]
    fn a_socket_becomes_an_argument() {
        let dir = tempfile::tempdir().unwrap();
        let command = dir.path().join(COMMAND);
        std::fs::write(&command, "").unwrap();
        let plain = Bridge::at(command.clone(), None).unwrap();
        assert!(plain.args().is_empty());
        let own = Bridge::at(command, Some(Path::new("/s/t.sock"))).unwrap();
        assert_eq!(own.args(), ["--socket", "/s/t.sock"]);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_read_only_volume_is_temporary() {
        // macOS keeps its own files on a sealed, read-only volume.
        assert_eq!(
            Bridge::at("/bin/ls".into(), None),
            Err(BridgeProblem::Temporary)
        );
    }
}
