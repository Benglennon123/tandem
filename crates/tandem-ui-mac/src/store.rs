//! The session file: loading it on launch and writing it as the human browses.
//!
//! The session lives at `<profile>/session.json` as a versioned [`SavedSession`].
//! Writes happen on a background thread and are debounced: a burst of changes,
//! such as a page reporting its title and URL, becomes one write. The thread
//! writes after [`QUIET`] without changes, and at least every [`MAX_DELAY`].
//! Each write goes to a temp file that is synced to disk and renamed into
//! place, so a crash never leaves half a file. The file it replaces is kept as
//! `session.json.bak`, which loading falls back to if the main file is bad.

use std::fs;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::UiMacError;
use crate::model::saved::{OLDEST_VERSION, SavedSession, VERSION};

/// File name of the session inside the profile directory.
pub const FILE_NAME: &str = "session.json";

/// How long the session must stay unchanged before it is written.
pub const QUIET: Duration = Duration::from_millis(500);

/// Longest a change waits to be written while changes keep coming.
pub const MAX_DELAY: Duration = Duration::from_secs(3);

/// A message to the writer thread.
enum Msg {
    /// The session changed.
    Save(Box<SavedSession>),
    /// Write anything pending now, then reply.
    Flush(Sender<()>),
}

/// Writes the session to the profile on a background thread.
///
/// Dropping it writes anything still pending.
#[derive(Debug)]
pub struct SessionStore {
    path: PathBuf,
    last: Option<SavedSession>,
    tx: Option<Sender<Msg>>,
    handle: Option<JoinHandle<()>>,
}

impl SessionStore {
    /// Starts a writer for the session file in `profile`. Does not read the file.
    pub fn start(profile: &Path) -> Result<Self, UiMacError> {
        let path = profile.join(FILE_NAME);
        let (tx, rx) = mpsc::channel();
        let thread_path = path.clone();
        let handle = std::thread::Builder::new()
            .name("tandem-session-writer".to_owned())
            .spawn(move || writer_loop(&thread_path, &rx))
            .map_err(|e| UiMacError::SessionStore(format!("spawning the writer: {e}")))?;
        Ok(Self {
            path,
            last: None,
            tx: Some(tx),
            handle: Some(handle),
        })
    }

    /// The session file this store writes.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Records the current session. Queues a write only if it changed since the last call.
    pub fn update(&mut self, session: SavedSession) {
        if self.last.as_ref() == Some(&session) {
            return;
        }
        if let Some(tx) = &self.tx
            && tx.send(Msg::Save(Box::new(session.clone()))).is_err()
        {
            tracing::warn!("session writer stopped, changes are not saved");
        }
        self.last = Some(session);
    }

    /// Writes any pending change now and waits for it. Call before quitting.
    pub fn flush(&self) {
        let Some(tx) = &self.tx else { return };
        let (ack, done) = mpsc::channel();
        if tx.send(Msg::Flush(ack)).is_ok() {
            // An error means the thread exited, so there is nothing left to wait for.
            let _ = done.recv();
        }
    }
}

impl Drop for SessionStore {
    fn drop(&mut self) {
        // Closing the channel makes the thread write what is pending and exit.
        drop(self.tx.take());
        if let Some(handle) = self.handle.take()
            && handle.join().is_err()
        {
            tracing::error!("session writer thread panicked");
        }
    }
}

/// Runs until every sender is gone. Writes pending changes before it exits.
fn writer_loop(path: &Path, rx: &Receiver<Msg>) {
    let mut pending: Option<Box<SavedSession>> = None;
    let mut first_change = Instant::now();
    let mut last_change = Instant::now();
    loop {
        let msg = match &pending {
            None => match rx.recv() {
                Ok(msg) => msg,
                Err(_) => return,
            },
            Some(_) => {
                let deadline = (last_change + QUIET).min(first_change + MAX_DELAY);
                let wait = deadline.saturating_duration_since(Instant::now());
                match rx.recv_timeout(wait) {
                    Ok(msg) => msg,
                    Err(RecvTimeoutError::Timeout) => {
                        write_pending(path, &mut pending);
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => {
                        write_pending(path, &mut pending);
                        return;
                    }
                }
            }
        };
        match msg {
            Msg::Save(session) => {
                let now = Instant::now();
                if pending.is_none() {
                    first_change = now;
                }
                last_change = now;
                pending = Some(session);
            }
            Msg::Flush(ack) => {
                write_pending(path, &mut pending);
                let _ = ack.send(());
            }
        }
    }
}

/// Writes and clears the pending session, logging any failure.
fn write_pending(path: &Path, pending: &mut Option<Box<SavedSession>>) {
    if let Some(session) = pending.take()
        && let Err(error) = write(path, &session)
    {
        tracing::warn!(path = %path.display(), %error, "could not save the session");
    }
}

/// Writes a session file atomically and keeps the file it replaces as a backup.
///
/// The JSON goes to a temp file that is synced to disk before anything else
/// moves, so a crash or power loss leaves either the old file or the new one,
/// never half of one. The old file then becomes [`BACKUP_NAME`], and the temp
/// file takes its place. A crash between those two renames leaves only the
/// backup, which [`load`] falls back to.
pub fn write(path: &Path, session: &SavedSession) -> Result<(), UiMacError> {
    let io = |what: &str, p: &Path, e: std::io::Error| {
        UiMacError::SessionStore(format!("{what} {}: {e}", p.display()))
    };
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir).map_err(|e| io("creating", dir, e))?;
    let json = serde_json::to_vec_pretty(session)
        .map_err(|e| UiMacError::SessionStore(format!("encoding: {e}")))?;
    let tmp = path.with_extension("json.tmp");
    write_synced(&tmp, &json).map_err(|e| io("writing", &tmp, e))?;
    let backup = backup_path(path);
    match fs::rename(path, &backup) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(io("backing up", path, e)),
        _ => {}
    }
    fs::rename(&tmp, path).map_err(|e| io("renaming", path, e))?;
    // Make the renames themselves durable. Failing here loses nothing already
    // written, so it is only logged.
    if let Err(error) = fs::File::open(dir).and_then(|d| d.sync_all()) {
        tracing::debug!(%error, "could not sync the profile directory");
    }
    tracing::debug!(path = %path.display(), tabs = session.tab_count(), "session saved");
    Ok(())
}

/// Writes `bytes` to a new file at `path` and waits until they are on disk.
fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// File name of the previous session, kept beside it in the profile.
pub const BACKUP_NAME: &str = "session.json.bak";

/// Where the backup of the session at `path` lives.
fn backup_path(path: &Path) -> PathBuf {
    path.with_file_name(BACKUP_NAME)
}

/// Just the version, read before the rest so a newer format is not misread.
#[derive(Deserialize)]
struct Header {
    version: u32,
}

/// Why a session file could not be used.
enum Unusable {
    /// There is no file.
    Missing,
    /// The file exists but cannot be read, parsed or understood.
    Bad(String),
}

/// Loads the session saved in `profile`.
///
/// Returns `None` when there is no session yet. A file that cannot be read,
/// does not parse or has an unknown version is moved aside to
/// `session.json.bad` with a warning, so the browser still starts and the old
/// file is not lost. The backup from the write before is tried next, so a
/// truncated or corrupt file costs at most the last few seconds of changes.
/// Older versions are migrated with [`SavedSession::migrate`].
#[must_use]
pub fn load(profile: &Path) -> Option<SavedSession> {
    let path = profile.join(FILE_NAME);
    let backup = backup_path(&path);
    for file in [&path, &backup] {
        match read(file) {
            Ok(session) => {
                tracing::info!(path = %file.display(), tabs = session.tab_count(), "session loaded");
                return Some(session);
            }
            Err(Unusable::Missing) => {}
            Err(Unusable::Bad(error)) => set_aside(file, &error),
        }
    }
    None
}

/// Reads, parses and migrates one session file.
fn read(path: &Path) -> Result<SavedSession, Unusable> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Err(Unusable::Missing),
        Err(e) => return Err(Unusable::Bad(e.to_string())),
    };
    let header =
        serde_json::from_slice::<Header>(&bytes).map_err(|e| Unusable::Bad(e.to_string()))?;
    if !(OLDEST_VERSION..=VERSION).contains(&header.version) {
        return Err(Unusable::Bad(format!("unknown version {}", header.version)));
    }
    serde_json::from_slice::<SavedSession>(&bytes)
        .map(SavedSession::migrate)
        .map_err(|e| Unusable::Bad(e.to_string()))
}

/// Most files [`set_aside`] keeps before it reuses the last name.
const MAX_ASIDE: u32 = 9;

/// Moves an unusable file to `<name>.bad`, or `<name>.bad.2` and on if that is
/// taken, so one bad file never replaces another the human may want back. It is
/// also out of the way of the next write, which would otherwise make it the backup.
fn set_aside(path: &Path, error: &str) {
    let name = path
        .file_name()
        .map_or_else(Default::default, |n| n.to_string_lossy().into_owned());
    let aside = (1..=MAX_ASIDE)
        .map(|n| match n {
            1 => path.with_file_name(format!("{name}.bad")),
            n => path.with_file_name(format!("{name}.bad.{n}")),
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| path.with_file_name(format!("{name}.bad.{MAX_ASIDE}")));
    tracing::warn!(path = %path.display(), %error, aside = %aside.display(), "session not restored");
    if let Err(error) = fs::rename(path, &aside) {
        tracing::warn!(%error, "could not move the session file aside");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Browser, Sidebar};

    fn session(url: &str) -> SavedSession {
        let mut b = Browser::new("Personal");
        b.open_tab(url, "Title");
        SavedSession::capture(&b, &Sidebar::default())
    }

    #[test]
    fn missing_file_loads_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), None);
    }

    #[test]
    fn write_then_load_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let s = session("https://a.test/");
        write(&dir.path().join(FILE_NAME), &s).unwrap();
        assert_eq!(load(dir.path()), Some(s));
    }

    #[test]
    fn flush_writes_the_latest_change() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = SessionStore::start(dir.path()).unwrap();
        store.update(session("https://a.test/"));
        store.update(session("https://b.test/"));
        store.flush();
        let loaded = load(dir.path()).unwrap();
        assert_eq!(loaded.spaces[0].tabs[0].url, "https://b.test/");
    }

    #[test]
    fn writes_after_a_quiet_period_and_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = SessionStore::start(dir.path()).unwrap();
        store.update(session("https://a.test/"));
        assert_eq!(load(dir.path()), None, "debounced, not written yet");
        std::thread::sleep(QUIET * 3);
        assert!(load(dir.path()).is_some());

        store.update(session("https://c.test/"));
        drop(store);
        assert_eq!(
            load(dir.path()).unwrap().spaces[0].tabs[0].url,
            "https://c.test/"
        );
    }

    #[test]
    fn unchanged_session_is_written_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = SessionStore::start(dir.path()).unwrap();
        let s = session("https://a.test/");
        store.update(s.clone());
        store.flush();
        fs::remove_file(store.path()).unwrap();
        store.update(s);
        store.flush();
        assert!(!store.path().exists());
    }

    #[test]
    fn version_one_files_load_and_migrate() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let v1 =
            r#"{"version":1,"spaces":[{"name":"Home","pinned":[{"url":"https://mail.test/"}]}]}"#;
        fs::write(&path, v1).unwrap();
        let loaded = load(dir.path()).unwrap();
        assert_eq!(loaded.version, VERSION);
        assert_eq!(
            loaded.spaces[0].pinned[0].pinned_url.as_deref(),
            Some("https://mail.test/")
        );
        assert!(path.exists(), "a migrated file is kept");
    }

    #[test]
    fn bad_or_newer_files_are_moved_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        fs::write(&path, r#"{"version":99,"spaces":"later"}"#).unwrap();
        assert_eq!(load(dir.path()), None);
        assert!(!path.exists());
        assert!(dir.path().join("session.json.bad").exists());

        fs::write(&path, "not json").unwrap();
        assert_eq!(load(dir.path()), None);
        assert!(!path.exists());
    }

    fn url_of(session: &SavedSession) -> &str {
        &session.spaces[0].tabs[0].url
    }

    /// Writes `a` then `b`, so the profile holds `b` with `a` as its backup.
    fn two_writes(dir: &Path) -> PathBuf {
        let path = dir.join(FILE_NAME);
        write(&path, &session("https://a.test/")).unwrap();
        write(&path, &session("https://b.test/")).unwrap();
        path
    }

    #[test]
    fn each_write_keeps_the_file_before_as_the_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = two_writes(dir.path());
        assert_eq!(url_of(&load(dir.path()).unwrap()), "https://b.test/");
        let bak: SavedSession =
            serde_json::from_slice(&fs::read(dir.path().join(BACKUP_NAME)).unwrap()).unwrap();
        assert_eq!(url_of(&bak), "https://a.test/");
        assert!(
            !path.with_extension("json.tmp").exists(),
            "no temp file is left"
        );
    }

    #[test]
    fn a_truncated_file_falls_back_to_the_backup_and_keeps_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = two_writes(dir.path());
        let full = fs::read(&path).unwrap();
        fs::write(&path, &full[..full.len() / 2]).unwrap();
        let bak_before = fs::read(dir.path().join(BACKUP_NAME)).unwrap();

        let loaded = load(dir.path()).unwrap();
        assert_eq!(url_of(&loaded), "https://a.test/");
        assert_eq!(
            fs::read(dir.path().join("session.json.bad")).unwrap(),
            &full[..full.len() / 2],
            "the truncated file is kept for the human"
        );

        // The next save must not turn the bad file, or anything else, into the backup.
        let mut store = SessionStore::start(dir.path()).unwrap();
        store.update(session("https://c.test/"));
        store.flush();
        assert_eq!(fs::read(dir.path().join(BACKUP_NAME)).unwrap(), bak_before);
        assert_eq!(url_of(&load(dir.path()).unwrap()), "https://c.test/");
    }

    #[test]
    fn an_empty_or_junk_file_falls_back_to_the_backup() {
        for junk in [
            &b""[..],
            b"\0\0\0\0",
            b"{\"version\":4,\"spaces\":[{\"name\":",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = two_writes(dir.path());
            fs::write(&path, junk).unwrap();
            let loaded = load(dir.path()).unwrap();
            assert_eq!(url_of(&loaded), "https://a.test/", "junk {junk:?}");
        }
    }

    #[test]
    fn a_crash_between_the_renames_loads_the_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = two_writes(dir.path());
        // The old file became the backup, then the process died before the
        // temp file was renamed into place.
        fs::rename(&path, dir.path().join(BACKUP_NAME)).unwrap();
        fs::write(path.with_extension("json.tmp"), b"{\"version\":4,").unwrap();
        assert_eq!(url_of(&load(dir.path()).unwrap()), "https://b.test/");
        // The next write replaces the stale temp file.
        write(&path, &session("https://c.test/")).unwrap();
        assert_eq!(url_of(&load(dir.path()).unwrap()), "https://c.test/");
    }

    #[test]
    fn a_half_written_temp_file_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = two_writes(dir.path());
        fs::write(path.with_extension("json.tmp"), b"{\"vers").unwrap();
        assert_eq!(url_of(&load(dir.path()).unwrap()), "https://b.test/");
    }

    #[test]
    fn bad_main_and_backup_start_fresh_and_both_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = two_writes(dir.path());
        fs::write(&path, "main junk").unwrap();
        fs::write(dir.path().join(BACKUP_NAME), "backup junk").unwrap();
        assert_eq!(load(dir.path()), None);
        let bad = |name: &str| fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(bad("session.json.bad"), "main junk");
        assert_eq!(bad("session.json.bak.bad"), "backup junk");
    }

    #[test]
    fn a_second_bad_file_does_not_replace_the_first() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        fs::write(&path, "first").unwrap();
        assert_eq!(load(dir.path()), None);
        fs::write(&path, "second").unwrap();
        assert_eq!(load(dir.path()), None);
        let bad = |name: &str| fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(bad("session.json.bad"), "first");
        assert_eq!(bad("session.json.bad.2"), "second");
    }

    #[test]
    fn an_unreadable_file_is_moved_aside_before_anything_is_saved() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        write(&path, &session("https://a.test/")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read(&path).is_ok() {
            // Running as root, which reads anything. Nothing to test.
            return;
        }
        assert_eq!(load(dir.path()), None);
        let aside = dir.path().join("session.json.bad");
        fs::set_permissions(&aside, fs::Permissions::from_mode(0o600)).unwrap();
        write(&path, &session("https://fresh.test/")).unwrap();
        let kept: SavedSession = serde_json::from_slice(&fs::read(&aside).unwrap()).unwrap();
        assert_eq!(
            url_of(&kept),
            "https://a.test/",
            "the unread session survives"
        );
    }
}
