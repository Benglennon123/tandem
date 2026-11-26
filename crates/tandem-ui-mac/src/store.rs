//! The session file: loading it on launch and writing it as the human browses.
//!
//! The session lives at `<profile>/session.json` as a versioned [`SavedSession`].
//! Writes happen on a background thread and are debounced: a burst of changes,
//! such as a page reporting its title and URL, becomes one write. The thread
//! writes after [`QUIET`] without changes, and at least every [`MAX_DELAY`].
//! Each write goes to a temp file first and is renamed into place, so a crash
//! never leaves half a file.

use std::fs;
use std::io::ErrorKind;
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

/// Writes a session file atomically.
pub fn write(path: &Path, session: &SavedSession) -> Result<(), UiMacError> {
    let io = |what: &str, p: &Path, e: std::io::Error| {
        UiMacError::SessionStore(format!("{what} {}: {e}", p.display()))
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| io("creating", dir, e))?;
    }
    let json = serde_json::to_vec_pretty(session)
        .map_err(|e| UiMacError::SessionStore(format!("encoding: {e}")))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| io("writing", &tmp, e))?;
    fs::rename(&tmp, path).map_err(|e| io("renaming", path, e))?;
    tracing::debug!(path = %path.display(), tabs = session.tab_count(), "session saved");
    Ok(())
}

/// Just the version, read before the rest so a newer format is not misread.
#[derive(Deserialize)]
struct Header {
    version: u32,
}

/// Loads the session saved in `profile`.
///
/// Returns `None` when there is no session yet. A file that cannot be read,
/// does not parse or has an unknown version is moved aside to `session.json.bad`
/// with a warning, so the browser still starts and the old file is not lost.
/// Older versions are migrated with [`SavedSession::migrate`].
#[must_use]
pub fn load(profile: &Path) -> Option<SavedSession> {
    let path = profile.join(FILE_NAME);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return None,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "could not read the session");
            return None;
        }
    };
    let parsed = serde_json::from_slice::<Header>(&bytes)
        .map_err(|e| e.to_string())
        .and_then(|h| {
            if (OLDEST_VERSION..=VERSION).contains(&h.version) {
                serde_json::from_slice::<SavedSession>(&bytes)
                    .map(SavedSession::migrate)
                    .map_err(|e| e.to_string())
            } else {
                Err(format!("unknown version {}", h.version))
            }
        });
    match parsed {
        Ok(session) => {
            tracing::info!(path = %path.display(), tabs = session.tab_count(), "session loaded");
            Some(session)
        }
        Err(error) => {
            let aside = path.with_extension("json.bad");
            tracing::warn!(path = %path.display(), %error, aside = %aside.display(), "session not restored");
            if let Err(error) = fs::rename(&path, &aside) {
                tracing::warn!(%error, "could not move the session file aside");
            }
            None
        }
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
}
