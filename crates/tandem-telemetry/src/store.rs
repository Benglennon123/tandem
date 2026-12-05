//! The telemetry folder, `<profile>/telemetry/`.
//!
//! - `id`: the random install ID. Deleted when both switches go off, so turning
//!   telemetry back on starts as a new, unlinked install.
//! - `pending.jsonl`: events not sent before the last quit.
//! - `sent.jsonl`: every event this install recorded, one JSON line each, so
//!   anyone can read exactly what left their Mac. Kept under [`LOG_LIMIT`].
//! - `crashes/`: panic reports written as tandem went down, sent on the next launch.
//! - `running`: there while tandem runs, so the next launch knows whether it quit
//!   normally. See `exit`.

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use crate::TelemetryError;
use crate::wire::Record;

/// The log is cut back to its newer half past this many bytes.
pub(crate) const LOG_LIMIT: u64 = 1024 * 1024;

/// The telemetry folder of one profile.
#[derive(Debug, Clone)]
pub(crate) struct Folder {
    dir: PathBuf,
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> TelemetryError + '_ {
    move |source| TelemetryError::Io {
        path: path.to_owned(),
        source,
    }
}

impl Folder {
    /// The folder under `profile`. Nothing is created yet.
    pub(crate) fn new(profile: &Path) -> Self {
        Self {
            dir: profile.join("telemetry"),
        }
    }

    /// The folder itself.
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where crash reports wait for the next launch.
    pub(crate) fn crashes(&self) -> PathBuf {
        self.dir.join("crashes")
    }

    /// The marker of a run that has not quit yet.
    pub(crate) fn running(&self) -> PathBuf {
        self.dir.join("running")
    }

    /// The local log of what was recorded.
    pub(crate) fn log(&self) -> PathBuf {
        self.dir.join("sent.jsonl")
    }

    fn id_path(&self) -> PathBuf {
        self.dir.join("id")
    }

    fn pending_path(&self) -> PathBuf {
        self.dir.join("pending.jsonl")
    }

    /// The install ID, made and saved on first use.
    pub(crate) fn install_id(&self) -> Result<String, TelemetryError> {
        let path = self.id_path();
        if let Ok(id) = fs::read_to_string(&path) {
            let id = id.trim();
            if uuid::Uuid::parse_str(id).is_ok() {
                return Ok(id.to_owned());
            }
        }
        fs::create_dir_all(&self.dir).map_err(io(&self.dir))?;
        let id = uuid::Uuid::new_v4().to_string();
        fs::write(&path, &id).map_err(io(&path))?;
        Ok(id)
    }

    /// Whole weeks since the install ID was made, from its file's age. Zero for
    /// a fresh install or when the file cannot be read.
    pub(crate) fn install_week(&self) -> u64 {
        let modified = fs::metadata(self.id_path()).and_then(|m| m.modified());
        let age = modified
            .ok()
            .and_then(|t| std::time::SystemTime::now().duration_since(t).ok());
        age.map_or(0, |a| a.as_secs() / (7 * 86_400))
    }

    /// True the first time it is asked on each UTC day, for daily summaries.
    /// The day is kept in `daily`, so a relaunch the same day says false.
    pub(crate) fn take_daily(&self, today: u64) -> bool {
        let path = self.dir.join("daily");
        let last = fs::read_to_string(&path)
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok());
        if last == Some(today) {
            return false;
        }
        if fs::create_dir_all(&self.dir).is_err() || fs::write(&path, today.to_string()).is_err() {
            // Without the stamp every launch would send one. Send none instead.
            return false;
        }
        true
    }

    /// Forgets the install ID, events waiting to be sent and crash reports.
    /// The log stays, so the human can still see what was sent.
    pub(crate) fn forget(&self) {
        for path in [self.id_path(), self.pending_path()] {
            if let Err(error) = fs::remove_file(&path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(%error, "could not remove telemetry file");
            }
        }
        let _ = fs::remove_dir_all(self.crashes());
    }

    /// Saves events that could not be sent yet.
    pub(crate) fn save_pending(&self, records: &[Record]) -> Result<(), TelemetryError> {
        let path = self.pending_path();
        if records.is_empty() {
            let _ = fs::remove_file(&path);
            return Ok(());
        }
        fs::create_dir_all(&self.dir).map_err(io(&self.dir))?;
        fs::write(&path, lines(records)?).map_err(io(&path))
    }

    /// Takes the events saved by the last launch. Lines that do not read are
    /// dropped.
    pub(crate) fn take_pending(&self) -> Vec<Record> {
        let path = self.pending_path();
        let Ok(text) = fs::read_to_string(&path) else {
            return Vec::new();
        };
        let _ = fs::remove_file(&path);
        text.lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    /// Appends records to the local log, cutting it back when it grows too big.
    pub(crate) fn append_log(&self, records: &[Record]) -> Result<(), TelemetryError> {
        if records.is_empty() {
            return Ok(());
        }
        let path = self.log();
        fs::create_dir_all(&self.dir).map_err(io(&self.dir))?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(io(&path))?;
        file.write_all(&lines(records)?).map_err(io(&path))?;
        if file.metadata().map(|m| m.len()).unwrap_or(0) > LOG_LIMIT {
            drop(file);
            trim_log(&path)?;
        }
        Ok(())
    }
}

/// Records as JSON lines.
fn lines(records: &[Record]) -> Result<Vec<u8>, TelemetryError> {
    let mut out = Vec::new();
    for r in records {
        serde_json::to_writer(&mut out, r)?;
        out.push(b'\n');
    }
    Ok(out)
}

/// Keeps the newer half of the log's lines.
fn trim_log(path: &Path) -> Result<(), TelemetryError> {
    let text = fs::read_to_string(path).map_err(io(path))?;
    let all: Vec<&str> = text.lines().collect();
    let keep = &all[all.len() / 2..];
    let mut out = keep.join("\n");
    out.push('\n');
    fs::write(path, out).map_err(io(path))
}

#[cfg(test)]
mod tests {
    use serde_json::Map;

    use super::*;

    fn record(event: &str) -> Record {
        Record {
            event: event.into(),
            distinct_id: "i".into(),
            timestamp: "t".into(),
            properties: Map::new(),
        }
    }

    #[test]
    fn the_install_id_is_kept_until_forgotten() -> Result<(), TelemetryError> {
        let dir = tempfile::tempdir().map_err(io(Path::new(".")))?;
        let folder = Folder::new(dir.path());
        let id = folder.install_id()?;
        assert_eq!(folder.install_id()?, id);
        folder.forget();
        assert_ne!(folder.install_id()?, id);
        Ok(())
    }

    #[test]
    fn a_daily_summary_is_due_once_a_day() -> Result<(), TelemetryError> {
        let dir = tempfile::tempdir().map_err(io(Path::new(".")))?;
        let folder = Folder::new(dir.path());
        assert!(folder.take_daily(20_000));
        assert!(!folder.take_daily(20_000));
        assert!(folder.take_daily(20_001));
        let _ = folder.install_id()?;
        assert_eq!(folder.install_week(), 0);
        Ok(())
    }

    #[test]
    fn pending_events_survive_one_quit() -> Result<(), TelemetryError> {
        let dir = tempfile::tempdir().map_err(io(Path::new(".")))?;
        let folder = Folder::new(dir.path());
        folder.save_pending(&[record("a"), record("b")])?;
        let back = folder.take_pending();
        assert_eq!(back.len(), 2);
        assert!(folder.take_pending().is_empty());
        Ok(())
    }

    #[test]
    fn the_log_is_cut_back_past_its_limit() -> Result<(), TelemetryError> {
        let dir = tempfile::tempdir().map_err(io(Path::new(".")))?;
        let folder = Folder::new(dir.path());
        let big: Vec<Record> = (0..20_000).map(|i| record(&format!("event-{i}"))).collect();
        folder.append_log(&big)?;
        let len = fs::metadata(folder.log())
            .map_err(io(Path::new(".")))?
            .len();
        assert!(len <= LOG_LIMIT);
        let text = fs::read_to_string(folder.log()).map_err(io(Path::new(".")))?;
        assert!(text.ends_with("event-19999\"}\n") || text.contains("event-19999"));
        Ok(())
    }
}
