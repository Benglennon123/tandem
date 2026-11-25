//! Cookie persistence on disk.
//!
//! Each session's jar lives in `<profile>/cookies/<session-id>.json`. The file holds a
//! format version and the persistent cookies. Session cookies are never written.
//!
//! Writes happen on a background thread so callers never wait on disk. Each change
//! sends the session ID to the thread. The thread drains its queue, then snapshots and
//! writes every dirty jar once, so a burst of `Set-Cookie` headers costs one write.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};
use tandem_core::SessionId;
use uuid::Uuid;

use crate::cookie::now_ms;
use crate::{Cookie, SessionError};

/// Current on-disk format version. Bump it when the file layout changes.
pub(crate) const FORMAT_VERSION: u32 = 1;

/// Subdirectory of the profile that holds the cookie files.
const COOKIE_DIR: &str = "cookies";

/// Shared jars, keyed by session.
pub(crate) type Jars = Arc<Mutex<HashMap<SessionId, Vec<Cookie>>>>;

/// The JSON file for one session.
#[derive(Debug, Serialize, Deserialize)]
struct JarFile {
    /// Format version. Files with another version are skipped.
    version: u32,
    /// Persistent cookies in creation order.
    cookies: Vec<Cookie>,
}

/// A message to the writer thread.
#[derive(Debug)]
enum Msg {
    /// The session's jar changed.
    Dirty(SessionId),
    /// Reply once every earlier change is on disk.
    Flush(Sender<()>),
    /// Write what is pending and stop.
    Stop,
}

/// Handle to the background writer. Dropping it writes pending changes and joins.
#[derive(Debug)]
pub(crate) struct Persister {
    tx: Sender<Msg>,
    handle: Option<JoinHandle<()>>,
}

impl Persister {
    /// Starts the writer thread for jars stored under `profile`.
    pub(crate) fn start(profile: &Path, jars: Jars) -> Result<Self, SessionError> {
        let dir = profile.join(COOKIE_DIR);
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::Builder::new()
            .name("tandem-session-writer".to_owned())
            .spawn(move || writer_loop(&dir, &jars, &rx))
            .map_err(|source| SessionError::Io {
                path: profile.to_owned(),
                source,
            })?;
        Ok(Self {
            tx,
            handle: Some(handle),
        })
    }

    /// Marks a session's jar as changed. Never blocks.
    pub(crate) fn mark_dirty(&self, session: SessionId) {
        if self.tx.send(Msg::Dirty(session)).is_err() {
            tracing::warn!(%session, "cookie writer has stopped, change not saved");
        }
    }

    /// Blocks until every earlier change is on disk.
    pub(crate) fn flush(&self) {
        let (ack_tx, ack_rx) = mpsc::channel();
        if self.tx.send(Msg::Flush(ack_tx)).is_ok() {
            // An error here means the thread exited, so there is nothing left to wait for.
            let _ = ack_rx.recv();
        }
    }
}

impl Drop for Persister {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Stop);
        if let Some(handle) = self.handle.take()
            && handle.join().is_err()
        {
            tracing::error!("cookie writer thread panicked");
        }
    }
}

/// Runs until [`Msg::Stop`] or until every sender is gone.
fn writer_loop(dir: &Path, jars: &Jars, rx: &Receiver<Msg>) {
    while let Ok(first) = rx.recv() {
        let mut dirty = HashSet::new();
        let mut acks = Vec::new();
        let mut stop = false;
        for msg in std::iter::once(first).chain(rx.try_iter()) {
            match msg {
                Msg::Dirty(s) => {
                    dirty.insert(s);
                }
                Msg::Flush(ack) => acks.push(ack),
                Msg::Stop => stop = true,
            }
        }
        for session in dirty {
            let cookies = snapshot(jars, session);
            if let Err(e) = write_jar(dir, session, cookies) {
                tracing::warn!(%session, error = %e, "failed to save cookies");
            }
        }
        for ack in acks {
            let _ = ack.send(());
        }
        if stop {
            break;
        }
    }
}

/// Copies the persistent, unexpired cookies of one session.
fn snapshot(jars: &Jars, session: SessionId) -> Vec<Cookie> {
    let now = now_ms();
    let jars = jars.lock().unwrap_or_else(PoisonError::into_inner);
    jars.get(&session)
        .map(|jar| {
            jar.iter()
                .filter(|c| c.is_persistent() && !c.is_expired(now))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// The file path for one session's jar.
fn jar_path(dir: &Path, session: SessionId) -> PathBuf {
    dir.join(format!("{session}.json"))
}

/// Writes one jar atomically, or removes its file if the jar is empty.
fn write_jar(dir: &Path, session: SessionId, cookies: Vec<Cookie>) -> Result<(), SessionError> {
    let path = jar_path(dir, session);
    let io = |path: &Path| {
        let path = path.to_owned();
        move |source| SessionError::Io { path, source }
    };
    if cookies.is_empty() {
        return match fs::remove_file(&path) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(io(&path)(e)),
            _ => Ok(()),
        };
    }
    fs::create_dir_all(dir).map_err(io(dir))?;
    let file = JarFile {
        version: FORMAT_VERSION,
        cookies,
    };
    let json = serde_json::to_vec_pretty(&file).map_err(SessionError::Json)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(io(&tmp))?;
    fs::rename(&tmp, &path).map_err(io(&path))?;
    tracing::debug!(%session, path = %path.display(), "cookies saved");
    Ok(())
}

/// Loads every jar under `profile`, dropping session and expired cookies.
///
/// A missing directory is an empty profile. A file that cannot be read or has an
/// unknown version is skipped with a warning, so one bad file does not stop startup.
pub(crate) fn load_all(
    profile: &Path,
    now: i64,
) -> Result<HashMap<SessionId, Vec<Cookie>>, SessionError> {
    let dir = profile.join(COOKIE_DIR);
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(source) => return Err(SessionError::Io { path: dir, source }),
    };
    let mut jars = HashMap::new();
    for entry in entries {
        let path = match entry {
            Ok(entry) => entry.path(),
            Err(source) => {
                return Err(SessionError::Io {
                    path: dir.clone(),
                    source,
                });
            }
        };
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(session) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| Uuid::parse_str(s).ok())
            .map(SessionId::from)
        else {
            continue;
        };
        match load_jar(&path, now) {
            Ok(cookies) => {
                tracing::debug!(%session, count = cookies.len(), "cookies loaded");
                jars.insert(session, cookies);
            }
            Err(e) => tracing::warn!(path = %path.display(), error = %e, "skipping cookie file"),
        }
    }
    Ok(jars)
}

/// Reads one jar file and keeps its persistent, unexpired cookies.
fn load_jar(path: &Path, now: i64) -> Result<Vec<Cookie>, SessionError> {
    let bytes = fs::read(path).map_err(|source| SessionError::Io {
        path: path.to_owned(),
        source,
    })?;
    let file: JarFile = serde_json::from_slice(&bytes).map_err(SessionError::Json)?;
    if file.version != FORMAT_VERSION {
        return Err(SessionError::UnknownVersion(file.version));
    }
    Ok(file
        .cookies
        .into_iter()
        .filter(|c| c.is_persistent() && !c.is_expired(now))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_drops_session_and_expired_cookies() {
        let dir = tempfile::tempdir().unwrap();
        let session = SessionId::new();
        let mut keep = Cookie::new("keep", "1", "e.com");
        keep.expires_at = Some(2_000);
        let mut expired = Cookie::new("old", "1", "e.com");
        expired.expires_at = Some(500);
        let session_only = Cookie::new("tmp", "1", "e.com");
        let file = JarFile {
            version: FORMAT_VERSION,
            cookies: vec![keep.clone(), expired, session_only],
        };
        let cookie_dir = dir.path().join(COOKIE_DIR);
        fs::create_dir_all(&cookie_dir).unwrap();
        fs::write(
            jar_path(&cookie_dir, session),
            serde_json::to_vec(&file).unwrap(),
        )
        .unwrap();

        let jars = load_all(dir.path(), 1_000).unwrap();
        assert_eq!(jars[&session], vec![keep]);
    }

    #[test]
    fn unknown_version_and_junk_files_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let cookie_dir = dir.path().join(COOKIE_DIR);
        fs::create_dir_all(&cookie_dir).unwrap();
        let future = SessionId::new();
        fs::write(
            jar_path(&cookie_dir, future),
            r#"{"version":99,"cookies":[]}"#,
        )
        .unwrap();
        fs::write(jar_path(&cookie_dir, SessionId::new()), "not json").unwrap();
        fs::write(cookie_dir.join("notes.txt"), "hi").unwrap();

        assert!(load_all(dir.path(), 0).unwrap().is_empty());
    }

    #[test]
    fn missing_profile_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load_all(&dir.path().join("nope"), 0).unwrap().is_empty());
    }
}
