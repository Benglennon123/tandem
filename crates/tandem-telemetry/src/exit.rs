//! How the last run ended, for the crash-free sessions rate.
//!
//! [`begin`] leaves a marker, `<profile>/telemetry/running`, and [`end`] removes it
//! when tandem quits normally. A marker still there at the next launch means the
//! run before ended some other way: a crash, a forced quit, a kill or power loss.

use std::fs;
use std::io::ErrorKind;

use crate::store::Folder;

/// How the run before this one ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviousExit {
    /// It quit normally.
    Clean,
    /// It crashed, was killed or lost power.
    Unclean,
    /// There was no run before in this profile, or it predates the marker.
    Unknown,
}

impl PreviousExit {
    /// The name sent with `app_started`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Unclean => "unclean",
            Self::Unknown => "unknown",
        }
    }
}

/// Reads how the last run ended and marks this one as running.
pub(crate) fn begin(folder: &Folder) -> PreviousExit {
    let marker = folder.running();
    let ran_before = folder.dir().join("id").exists() || folder.log().exists();
    let previous = match fs::metadata(&marker) {
        Ok(_) => PreviousExit::Unclean,
        Err(e) if e.kind() == ErrorKind::NotFound && ran_before => PreviousExit::Clean,
        Err(_) => PreviousExit::Unknown,
    };
    if let Err(error) = fs::create_dir_all(folder.dir()).and_then(|()| fs::write(&marker, b"")) {
        tracing::debug!(%error, "could not mark the run");
    }
    previous
}

/// Marks this run as ended normally.
pub(crate) fn end(folder: &Folder) {
    match fs::remove_file(folder.running()) {
        Err(e) if e.kind() != ErrorKind::NotFound => {
            tracing::debug!(error = %e, "could not clear the run marker");
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_that_never_ended_reads_as_unclean() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Folder::new(dir.path());
        assert_eq!(begin(&folder), PreviousExit::Unknown, "first launch");
        // Killed: no end.
        assert_eq!(begin(&folder), PreviousExit::Unclean);
        end(&folder);
        fs::write(folder.log(), b"").unwrap();
        assert_eq!(begin(&folder), PreviousExit::Clean);
        end(&folder);
        end(&folder);
    }
}
