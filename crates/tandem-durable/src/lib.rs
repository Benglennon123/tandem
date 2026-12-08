//! Profile files that survive a crash, a forced quit or power loss.
//!
//! [`write`] replaces a file so that whatever stops the process, at any moment,
//! the file holds either the old contents or the new, never a mix and never
//! nothing. It also keeps the file it replaces as `<name>.bak`. [`read`] tries the
//! file, then the backup, and moves any file it cannot use aside to `<name>.bad`
//! so it is never overwritten or lost.
//!
//! The steps of a write, and what a crash after each one leaves:
//!
//! 1. The bytes go to `<name>.tmp`, synced to disk. The old file is untouched.
//! 2. The old backup is removed. The old file is untouched.
//! 3. The old file is hard linked as the new backup. Both names hold the old file.
//! 4. The temp file is renamed over the file. That rename is atomic.
//! 5. The folder is synced, so the rename survives power loss too.
//!
//! The sync in step 1 uses `F_FULLFSYNC` on macOS, through `File::sync_all`, so the
//! bytes reach the disk itself and not only its cache. It costs a few milliseconds,
//! so callers on the main thread write only on a human's action.

use std::fs;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};

/// The suffix of the copy of the file before the last write.
pub const BACKUP: &str = "bak";

/// The suffix of a file [`read`] could not use.
pub const BAD: &str = "bad";

/// What [`read`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read<T> {
    /// The contents, from the file or its backup. `None` when neither could be used.
    pub value: Option<T>,
    /// True when the value came from the backup.
    pub from_backup: bool,
    /// Files that could not be read or parsed, and were moved aside.
    pub set_aside: Vec<PathBuf>,
}

/// How a [`read`] went, for logs and telemetry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The file was fine, or there was none yet.
    Clean,
    /// The file was missing or bad, and the backup was used.
    Backup,
    /// A file was there but nothing could be used, so the caller starts fresh.
    Fresh,
}

impl Outcome {
    /// A short name for logs and telemetry.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Backup => "backup",
            Self::Fresh => "fresh",
        }
    }
}

impl<T> Read<T> {
    /// How the read went.
    #[must_use]
    pub fn outcome(&self) -> Outcome {
        match (&self.value, self.from_backup) {
            (Some(_), true) => Outcome::Backup,
            (None, _) if !self.set_aside.is_empty() => Outcome::Fresh,
            _ => Outcome::Clean,
        }
    }

    /// The same read with its value changed by `f`.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Read<U> {
        Read {
            value: self.value.map(f),
            from_backup: self.from_backup,
            set_aside: self.set_aside,
        }
    }
}

/// Where the backup of `path` lives: `<name>.bak` beside it.
#[must_use]
pub fn backup_path(path: &Path) -> PathBuf {
    with_suffix(path, BACKUP)
}

/// Where a write of `path` stages its bytes: `<name>.tmp` beside it.
#[must_use]
pub fn temp_path(path: &Path) -> PathBuf {
    with_suffix(path, "tmp")
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(suffix);
    path.with_file_name(name)
}

/// Replaces the file at `path` with `bytes`, keeping the old file as its backup.
///
/// Creates the folder if needed. See the crate docs for what a crash leaves.
///
/// # Errors
/// The folder, the temp file or the rename failed. The old file is then untouched.
pub fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_until(path, bytes, &mut |_| false)
}

/// A point in [`write`] a test can stop at, as a crash would.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Half the bytes are in the temp file.
    TempTorn,
    /// The temp file is complete and synced.
    TempSynced,
    /// The old backup is gone.
    BackupRemoved,
    /// The old file is linked as the backup.
    BackupLinked,
    /// The temp file is renamed into place.
    Renamed,
}

/// [`write`], asking `crash` after each step whether to stop there.
fn write_until(
    path: &Path,
    bytes: &[u8],
    crash: &mut dyn FnMut(Step) -> bool,
) -> std::io::Result<()> {
    let dir = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    fs::create_dir_all(dir)?;
    let tmp = temp_path(path);
    {
        let mut file = fs::File::create(&tmp)?;
        let half = bytes.len() / 2;
        file.write_all(&bytes[..half])?;
        if crash(Step::TempTorn) {
            return Ok(());
        }
        file.write_all(&bytes[half..])?;
        file.sync_all()?;
    }
    if crash(Step::TempSynced) {
        return Ok(());
    }
    if path.exists() {
        let backup = backup_path(path);
        match fs::remove_file(&backup) {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                tracing::debug!(error = %e, "could not remove the old backup");
            }
            _ => {}
        }
        if crash(Step::BackupRemoved) {
            return Ok(());
        }
        // A link costs nothing and never leaves a moment with no file at `path`.
        // A copy is the fallback where links are refused. Losing the backup loses
        // nothing the new file does not hold, so a failure is only logged.
        if let Err(error) =
            fs::hard_link(path, &backup).or_else(|_| fs::copy(path, &backup).map(drop))
        {
            tracing::debug!(%error, "could not keep a backup");
        }
        if crash(Step::BackupLinked) {
            return Ok(());
        }
    }
    fs::rename(&tmp, path)?;
    if crash(Step::Renamed) {
        return Ok(());
    }
    // Makes the rename itself durable. Failing here loses nothing already
    // written, so it is only logged.
    if let Err(error) = fs::File::open(dir).and_then(|d| d.sync_all()) {
        tracing::debug!(%error, "could not sync the folder");
    }
    Ok(())
}

/// Reads the file at `path` with `parse`, or its backup when the file is missing or
/// cannot be used.
///
/// A file that cannot be read, or that `parse` refuses, is moved aside with
/// [`set_aside`], so the next write never turns it into the backup and the human
/// can still get it back. `parse` refusing a file from a newer tandem moves it aside
/// too, so a caller that wants to keep such a file must accept it.
pub fn read<T>(path: &Path, parse: impl Fn(&[u8]) -> Result<T, String>) -> Read<T> {
    let backup = backup_path(path);
    let mut set = Vec::new();
    for (file, from_backup) in [(path, false), (backup.as_path(), true)] {
        let error = match fs::read(file) {
            Ok(bytes) => match parse(&bytes) {
                Ok(value) => {
                    return Read {
                        value: Some(value),
                        from_backup,
                        set_aside: set,
                    };
                }
                Err(error) => error,
            },
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => e.to_string(),
        };
        tracing::warn!(file = %file.display(), %error, "file not usable, moved aside");
        set.extend(set_aside(file));
    }
    Read {
        value: None,
        from_backup: false,
        set_aside: set,
    }
}

/// Most files [`set_aside`] keeps before it reuses the last name.
const MAX_ASIDE: u32 = 9;

/// Moves `path` to `<name>.bad`, or `<name>.bad.2` and on if that is taken, so
/// one bad file never replaces another the human may want back. Returns where it
/// went, or `None` if it could not be moved.
pub fn set_aside(path: &Path) -> Option<PathBuf> {
    let aside = (1..=MAX_ASIDE)
        .map(|n| match n {
            1 => with_suffix(path, BAD),
            n => with_suffix(path, &format!("{BAD}.{n}")),
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| with_suffix(path, &format!("{BAD}.{MAX_ASIDE}")));
    match fs::rename(path, &aside) {
        Ok(()) => Some(aside),
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "could not move a file aside");
            None
        }
    }
}

/// Replaces the file at `path` with `bytes` for a cache: a crash leaves the old
/// file or the new, never a torn one, but a power loss may lose the write.
///
/// No backup and no sync, so it costs about what a plain write does. For files
/// that can be made again, such as the picture book's pictures. Creates the folder
/// if needed.
///
/// # Errors
/// The folder, the temp file or the rename failed. The old file is then untouched.
pub fn replace_cached(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = temp_path(path);
    fs::write(&temp, bytes)?;
    fs::rename(&temp, path).inspect_err(|_| {
        let _ = fs::remove_file(&temp);
    })
}

/// Removes the file at `path` and its backup, so a read cannot bring it back.
///
/// # Errors
/// The file exists and could not be removed.
pub fn remove(path: &Path) -> std::io::Result<()> {
    for file in [path.to_path_buf(), backup_path(path)] {
        match fs::remove_file(&file) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(bytes: &[u8]) -> Result<String, String> {
        let s = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
        // A whole value ends with a dot, so a torn one is refused.
        s.strip_suffix('.')
            .map(str::to_owned)
            .ok_or_else(|| "torn".to_owned())
    }

    fn file(dir: &Path) -> PathBuf {
        dir.join("thing.json")
    }

    #[test]
    fn writes_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        write(&file(dir.path()), b"one.").unwrap();
        let read = read(&file(dir.path()), text);
        assert_eq!(read.value.as_deref(), Some("one"));
        assert_eq!(read.outcome(), Outcome::Clean);
    }

    #[test]
    fn nothing_there_is_clean_and_empty() {
        let dir = tempfile::tempdir().unwrap();
        let read = read(&file(dir.path()), text);
        assert_eq!(read.value, None);
        assert_eq!(read.outcome(), Outcome::Clean);
    }

    #[test]
    fn each_write_keeps_the_one_before() {
        let dir = tempfile::tempdir().unwrap();
        let path = file(dir.path());
        write(&path, b"one.").unwrap();
        write(&path, b"two.").unwrap();
        assert_eq!(fs::read(backup_path(&path)).unwrap(), b"one.");
        assert!(!temp_path(&path).exists());
    }

    #[test]
    fn a_bad_file_falls_back_and_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = file(dir.path());
        write(&path, b"one.").unwrap();
        write(&path, b"two.").unwrap();
        fs::write(&path, b"tw").unwrap();
        let read = read(&path, text);
        assert_eq!(read.value.as_deref(), Some("one"));
        assert_eq!(read.outcome(), Outcome::Backup);
        assert_eq!(fs::read(dir.path().join("thing.json.bad")).unwrap(), b"tw");
        // The next write leaves the good backup alone.
        write(&path, b"three.").unwrap();
        assert_eq!(fs::read(backup_path(&path)).unwrap(), b"one.");
    }

    #[test]
    fn both_bad_starts_fresh_and_keeps_both() {
        let dir = tempfile::tempdir().unwrap();
        let path = file(dir.path());
        fs::write(&path, b"x").unwrap();
        fs::write(backup_path(&path), b"y").unwrap();
        let read = read(&path, text);
        assert_eq!(read.value, None);
        assert_eq!(read.outcome(), Outcome::Fresh);
        assert_eq!(read.set_aside.len(), 2);
    }

    #[test]
    fn bad_files_never_replace_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let path = file(dir.path());
        for junk in ["a", "b", "c"] {
            fs::write(&path, junk).unwrap();
            let _ = read(&path, text);
        }
        let got = |n: &str| fs::read_to_string(dir.path().join(n)).unwrap();
        assert_eq!(got("thing.json.bad"), "a");
        assert_eq!(got("thing.json.bad.2"), "b");
        assert_eq!(got("thing.json.bad.3"), "c");
    }

    #[test]
    fn remove_takes_the_backup_too() {
        let dir = tempfile::tempdir().unwrap();
        let path = file(dir.path());
        write(&path, b"one.").unwrap();
        write(&path, b"two.").unwrap();
        remove(&path).unwrap();
        assert_eq!(read(&path, text).value, None);
        remove(&path).unwrap();
    }

    /// A tiny seeded generator, so the property test needs no crate.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n
        }
    }

    const STEPS: [Step; 5] = [
        Step::TempTorn,
        Step::TempSynced,
        Step::BackupRemoved,
        Step::BackupLinked,
        Step::Renamed,
    ];

    /// Writes a run of values and crashes in the middle of a random one, at every
    /// step, many times over. The file must then read as the last finished value,
    /// or the one being written if its rename happened. Never as nothing, never as
    /// an older one, never torn.
    #[test]
    fn a_crash_at_any_step_keeps_the_last_finished_write() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        for round in 0..120 {
            let dir = tempfile::tempdir().unwrap();
            let path = file(dir.path());
            let finished = 1 + rng.below(5);
            for n in 0..finished {
                // Values of different lengths, so a mix of two is visible.
                write(
                    &path,
                    format!("value {n} {}.", "x".repeat(n as usize * 7)).as_bytes(),
                )
                .unwrap();
            }
            let at = STEPS[usize::try_from(rng.below(5)).unwrap()];
            let next = format!("value {finished} {}.", "x".repeat(finished as usize * 7));
            write_until(&path, next.as_bytes(), &mut |step| step == at).unwrap();

            let got = read(&path, text)
                .value
                .unwrap_or_else(|| panic!("round {round}: lost at {at:?}"));
            let last = format!(
                "value {} {}",
                finished - 1,
                "x".repeat((finished - 1) as usize * 7)
            );
            let want = if at == Step::Renamed {
                next.trim_end_matches('.')
            } else {
                &last
            };
            assert_eq!(got, want, "round {round}, crash at {at:?}");

            // The next write after the crash works and reads back.
            write(&path, b"after.").unwrap();
            assert_eq!(read(&path, text).value.as_deref(), Some("after"));
        }
    }

    #[test]
    fn a_cached_replace_keeps_no_backup_and_no_temp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pictures").join("1.jpg");
        replace_cached(&path, b"one").unwrap();
        replace_cached(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert!(!backup_path(&path).exists());
        assert!(!temp_path(&path).exists());
    }
}
