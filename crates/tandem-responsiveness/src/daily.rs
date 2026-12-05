//! Responsiveness through time: one line of JSON per tally, one file per UTC day,
//! in the profile's `responsiveness` folder. Kept for [`KEEP_DAYS`], like the
//! memory history. A line holds counts and histograms, and sites as registrable
//! domains. Never a URL, path, title or typed text.

use std::fs::{File, OpenOptions};
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};

use tandem_core::utc_day::{DAY_SECS, file_name, is_file_name};

use crate::ResponsivenessError;
use crate::tally::Tally;

/// Days of tallies kept. Older files are deleted when a new day's file starts.
pub const KEEP_DAYS: u64 = 30;

/// The folder for `profile`.
#[must_use]
pub fn dir_in(profile: &Path) -> PathBuf {
    profile.join("responsiveness")
}

/// Appends `tally` to its day's file in `dir`, filed by when it ended.
pub fn append(dir: &Path, tally: &Tally) -> Result<(), ResponsivenessError> {
    std::fs::create_dir_all(dir)?;
    let day = tally.to / DAY_SECS;
    let path = dir.join(file_name(day));
    if !path.exists() {
        prune(dir, day)?;
    }
    let mut line = serde_json::to_vec(tally)?;
    line.push(b'\n');
    // One write per line, so a reader never sees half of one.
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(&line)?;
    Ok(())
}

/// Every tally in `dir` that ended at or after `since`, oldest first. Lines that do
/// not parse are skipped.
pub fn read(dir: &Path, since: u64) -> Result<Vec<Tally>, ResponsivenessError> {
    let first = file_name(since / DAY_SECS);
    let mut names: Vec<String> = day_files(dir)?
        .into_iter()
        .filter(|name| *name >= first)
        .collect();
    names.sort();
    let mut tallies = Vec::new();
    for name in names {
        let file = BufReader::new(File::open(dir.join(name))?);
        for line in file.lines() {
            if let Ok(tally) = serde_json::from_str::<Tally>(&line?)
                && tally.to >= since
            {
                tallies.push(tally);
            }
        }
    }
    tallies.sort_by_key(|t| t.to);
    Ok(tallies)
}

fn prune(dir: &Path, today: u64) -> Result<(), ResponsivenessError> {
    let oldest = file_name(today.saturating_sub(KEEP_DAYS - 1));
    for name in day_files(dir)? {
        if name < oldest {
            std::fs::remove_file(dir.join(name))?;
        }
    }
    Ok(())
}

fn day_files(dir: &Path) -> std::io::Result<Vec<String>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut names = Vec::new();
    for entry in entries {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if is_file_name(&name) {
            names.push(name);
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::Action;
    use std::time::Duration;

    fn tally_at(to: u64) -> Tally {
        let mut t = Tally::starting(to - 60, 1);
        t.to = to;
        t.action(Action::TabSwitch, Some(Duration::from_millis(9)));
        t
    }

    #[test]
    fn tallies_come_back_in_order_from_their_day_files() -> Result<(), ResponsivenessError> {
        let dir = tempfile::tempdir()?;
        let day = 20_426 * DAY_SECS;
        append(dir.path(), &tally_at(day + 500))?;
        append(dir.path(), &tally_at(day + 100))?;
        append(dir.path(), &tally_at(day + DAY_SECS + 5))?;
        let all = read(dir.path(), 0)?;
        assert_eq!(all.len(), 3);
        assert!(all.windows(2).all(|w| w[0].to <= w[1].to));
        let recent = read(dir.path(), day + 400)?;
        assert_eq!(recent.len(), 2);
        assert!(dir.path().join("2025-12-04.jsonl").exists());
        Ok(())
    }

    #[test]
    fn old_days_are_pruned_when_a_new_day_starts() -> Result<(), ResponsivenessError> {
        let dir = tempfile::tempdir()?;
        let day = 20_426 * DAY_SECS;
        append(dir.path(), &tally_at(day + 100))?;
        append(dir.path(), &tally_at(day + KEEP_DAYS * DAY_SECS + 100))?;
        assert!(!dir.path().join("2025-12-04.jsonl").exists());
        assert_eq!(read(dir.path(), 0)?.len(), 1);
        Ok(())
    }

    #[test]
    fn a_missing_folder_reads_as_empty() -> Result<(), ResponsivenessError> {
        let dir = tempfile::tempdir()?;
        assert!(read(&dir.path().join("none"), 0)?.is_empty());
        Ok(())
    }
}
