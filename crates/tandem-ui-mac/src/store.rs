//! The session file: loading it on launch and writing it as the human browses.
//!
//! The session lives at `<profile>/session.json` as a versioned [`SavedSession`].
//! Every normal window saves into it: the first window at the top level, the
//! others in [`SavedSession::windows`], in the order they opened.
//!
//! Writes happen on a background thread and are debounced: a burst of changes,
//! such as a page reporting its title and URL, becomes one write. The thread
//! writes after [`QUIET`] without changes, and at least every [`MAX_DELAY`].
//! Each write goes through [`tandem_durable::write`], so a crash or power loss
//! leaves the old file or the new one, never half of one, and the file before is
//! kept as `session.json.bak`, which loading falls back to if the main file is bad.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Deserialize;
use tandem_core::SessionId;
use tandem_durable::Read;

use crate::UiMacError;
use crate::model::saved::{OLDEST_VERSION, SavedSession, VERSION};

/// File name of the session inside the profile directory.
pub const FILE_NAME: &str = "session.json";

/// File name of the previous session, kept beside it in the profile.
pub const BACKUP_NAME: &str = "session.json.bak";

/// How long the session must stay unchanged before it is written.
pub const QUIET: Duration = Duration::from_millis(300);

/// Longest a change waits to be written while changes keep coming. This bounds
/// what a crash can lose. The write runs on the writer thread, so a shorter
/// wait costs disk writes, never main thread time.
pub const MAX_DELAY: Duration = Duration::from_secs(1);

/// A message to the writer thread.
enum Msg {
    /// A window's session changed.
    Save(u64, Box<SavedSession>),
    /// A window closed while others stay open.
    Forget(u64),
    /// The app is quitting: windows closing from now on stay saved.
    Quitting,
    /// Write anything pending now, then reply.
    Flush(Sender<()>),
}

/// Writes the session to the profile on a background thread. Every normal
/// window shares one, through its own [`WindowSession`].
///
/// Dropping the last handle writes anything still pending.
#[derive(Debug)]
pub struct SessionStore {
    next_window: Cell<u64>,
    tx: Option<Sender<Msg>>,
    handle: Option<JoinHandle<()>>,
}

impl SessionStore {
    /// Starts a writer for the session file in `profile`. Does not read the file.
    pub fn start(profile: &Path) -> Result<Rc<Self>, UiMacError> {
        let path = profile.join(FILE_NAME);
        let (tx, rx) = mpsc::channel();
        let thread_path = path.clone();
        let handle = std::thread::Builder::new()
            .name("tandem-session-writer".to_owned())
            .spawn(move || writer_loop(&thread_path, &rx))
            .map_err(|e| UiMacError::SessionStore(format!("spawning the writer: {e}")))?;
        Ok(Rc::new(Self {
            next_window: Cell::new(0),
            tx: Some(tx),
            handle: Some(handle),
        }))
    }

    /// A handle for one more window. Windows are saved in the order their
    /// handles were made.
    #[must_use]
    pub fn window(self: &Rc<Self>) -> WindowSession {
        let key = self.next_window.get();
        self.next_window.set(key + 1);
        WindowSession {
            store: Rc::clone(self),
            key,
            last: None,
        }
    }

    /// Call as quitting starts. Windows that close after this stay in the file,
    /// so the next launch brings every one of them back.
    pub fn quitting(&self) {
        self.send(Msg::Quitting);
    }

    /// Writes any pending change now and waits for it. Call before quitting.
    pub fn flush(&self) {
        let (ack, done) = mpsc::channel();
        if self.send(Msg::Flush(ack)) {
            // An error means the thread exited, so there is nothing left to wait for.
            let _ = done.recv();
        }
    }

    fn send(&self, msg: Msg) -> bool {
        let sent = self.tx.as_ref().is_some_and(|tx| tx.send(msg).is_ok());
        if !sent {
            tracing::warn!("session writer stopped, changes are not saved");
        }
        sent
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

/// One window's place in the session file.
#[derive(Debug)]
pub struct WindowSession {
    store: Rc<SessionStore>,
    key: u64,
    last: Option<SavedSession>,
}

impl WindowSession {
    /// Records the window's current session. Queues a write only if it changed
    /// since the last call.
    pub fn update(&mut self, session: SavedSession) {
        if self.last.as_ref() == Some(&session) {
            return;
        }
        self.store
            .send(Msg::Save(self.key, Box::new(session.clone())));
        self.last = Some(session);
    }

    /// The window closed. Its tabs leave the file, unless the app is quitting or
    /// it was the last window saved.
    pub fn forget(&self) {
        self.store.send(Msg::Forget(self.key));
    }
}

/// What the writer thread holds: the last session of every window.
#[derive(Debug, Default)]
struct Windows {
    saved: BTreeMap<u64, SavedSession>,
    /// The last window closed while no other was saved. It stays in the file
    /// until another window saves, so closing the last window keeps its tabs.
    closed_last: Option<u64>,
    /// Named profiles of windows that left the file, for the next launch to delete.
    /// In the same write that drops the window, so a crash keeps both or neither.
    dropped: Vec<SessionId>,
    quitting: bool,
}

impl Windows {
    /// Applies one change. True when the file must be written again.
    fn apply(&mut self, msg: Msg) -> bool {
        match msg {
            Msg::Save(key, session) => {
                if let Some(closed) = self.closed_last.take_if(|c| *c != key) {
                    self.drop_window(closed);
                }
                self.saved.insert(key, *session);
                true
            }
            Msg::Forget(key) if !self.quitting && self.saved.contains_key(&key) => {
                if self.saved.len() > 1 {
                    self.drop_window(key);
                    true
                } else {
                    self.closed_last = Some(key);
                    false
                }
            }
            Msg::Quitting => {
                self.quitting = true;
                false
            }
            Msg::Forget(_) | Msg::Flush(_) => false,
        }
    }

    /// Takes a window out of the file for good, and its profiles with it.
    fn drop_window(&mut self, key: u64) {
        if let Some(window) = self.saved.remove(&key) {
            self.dropped
                .extend(window.profiles.iter().map(|p| p.session));
        }
    }

    /// The file's contents: the first window, with the others inside it.
    fn combined(&self) -> Option<SavedSession> {
        let mut windows = self.saved.values();
        let mut first = windows.next()?.clone();
        first.windows = windows.cloned().collect();
        first.dropped_profiles.clone_from(&self.dropped);
        first.dropped_profiles = first.profiles_to_delete();
        Some(first)
    }
}

/// Runs until every sender is gone. Writes pending changes before it exits.
fn writer_loop(path: &Path, rx: &Receiver<Msg>) {
    let mut windows = Windows::default();
    let mut pending = false;
    let mut first_change = Instant::now();
    let mut last_change = Instant::now();
    loop {
        let msg = if pending {
            let deadline = (last_change + QUIET).min(first_change + MAX_DELAY);
            let wait = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Ok(msg) => msg,
                Err(RecvTimeoutError::Timeout) => {
                    write_pending(path, &windows, &mut pending);
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    write_pending(path, &windows, &mut pending);
                    return;
                }
            }
        } else {
            match rx.recv() {
                Ok(msg) => msg,
                Err(_) => return,
            }
        };
        if let Msg::Flush(ack) = msg {
            write_pending(path, &windows, &mut pending);
            let _ = ack.send(());
            continue;
        }
        if windows.apply(msg) {
            let now = Instant::now();
            if !pending {
                first_change = now;
            }
            last_change = now;
            pending = true;
        }
    }
}

/// Writes the combined session if a change is pending, logging any failure.
fn write_pending(path: &Path, windows: &Windows, pending: &mut bool) {
    if !std::mem::take(pending) {
        return;
    }
    if let Some(session) = windows.combined()
        && let Err(error) = write(path, &session)
    {
        tracing::warn!(path = %path.display(), %error, "could not save the session");
    }
}

/// Writes a session file atomically and keeps the file it replaces as a backup.
/// See [`tandem_durable::write`] for what a crash at any moment leaves.
pub fn write(path: &Path, session: &SavedSession) -> Result<(), UiMacError> {
    let json = serde_json::to_vec_pretty(session)
        .map_err(|e| UiMacError::SessionStore(format!("encoding: {e}")))?;
    tandem_durable::write(path, &json)
        .map_err(|e| UiMacError::SessionStore(format!("writing {}: {e}", path.display())))?;
    tracing::debug!(path = %path.display(), tabs = session.tab_count(), "session saved");
    Ok(())
}

/// Just the version, read before the rest so a newer format is not misread.
#[derive(Deserialize)]
struct Header {
    version: u32,
}

/// Reads the session saved in `profile`, and how that went.
///
/// The value is `None` when there is no session yet. A file that cannot be read,
/// does not parse or has an unknown version is moved aside to
/// `session.json.bad` with a warning, so the browser still starts and the old
/// file is not lost. The backup from the write before is tried next, so a
/// truncated or corrupt file costs at most the last change. Older versions are
/// migrated with [`SavedSession::migrate`].
#[must_use]
pub fn read(profile: &Path) -> Read<SavedSession> {
    let read = tandem_durable::read(&profile.join(FILE_NAME), parse);
    match &read.value {
        Some(session) => {
            tracing::info!(
                tabs = session.tab_count(),
                windows = 1 + session.windows.len(),
                outcome = read.outcome().name(),
                "session loaded"
            );
        }
        None => tracing::info!(outcome = read.outcome().name(), "no session to restore"),
    }
    read
}

/// Parses and migrates one session file.
fn parse(bytes: &[u8]) -> Result<SavedSession, String> {
    let header = serde_json::from_slice::<Header>(bytes).map_err(|e| e.to_string())?;
    if !(OLDEST_VERSION..=VERSION).contains(&header.version) {
        return Err(format!("unknown version {}", header.version));
    }
    serde_json::from_slice::<SavedSession>(bytes)
        .map(SavedSession::migrate)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;
    use crate::model::{Browser, Sidebar};

    fn load(profile: &Path) -> Option<SavedSession> {
        read(profile).value
    }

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
        let store = SessionStore::start(dir.path()).unwrap();
        let mut window = store.window();
        window.update(session("https://a.test/"));
        window.update(session("https://b.test/"));
        store.flush();
        let loaded = load(dir.path()).unwrap();
        assert_eq!(loaded.spaces[0].tabs[0].url, "https://b.test/");
    }

    #[test]
    fn writes_after_a_quiet_period_and_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionStore::start(dir.path()).unwrap();
        let mut window = store.window();
        window.update(session("https://a.test/"));
        assert_eq!(load(dir.path()), None, "debounced, not written yet");
        std::thread::sleep(QUIET * 3);
        assert!(load(dir.path()).is_some());

        window.update(session("https://c.test/"));
        drop((window, store));
        assert_eq!(
            load(dir.path()).unwrap().spaces[0].tabs[0].url,
            "https://c.test/"
        );
    }

    #[test]
    fn unchanged_session_is_written_once() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionStore::start(dir.path()).unwrap();
        let mut window = store.window();
        let s = session("https://a.test/");
        window.update(s.clone());
        store.flush();
        fs::remove_file(dir.path().join(FILE_NAME)).unwrap();
        window.update(s);
        store.flush();
        assert!(!dir.path().join(FILE_NAME).exists());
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
        let store = SessionStore::start(dir.path()).unwrap();
        let mut window = store.window();
        window.update(session("https://c.test/"));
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
        // The next write works with the stale temp file still there.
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

    fn urls(session: &SavedSession) -> Vec<&str> {
        std::iter::once(session)
            .chain(&session.windows)
            .map(url_of)
            .collect()
    }

    #[test]
    fn every_window_is_saved_in_the_order_it_opened() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionStore::start(dir.path()).unwrap();
        let mut first = store.window();
        let mut second = store.window();
        second.update(session("https://two.test/"));
        first.update(session("https://one.test/"));
        store.flush();
        let loaded = load(dir.path()).unwrap();
        assert_eq!(urls(&loaded), ["https://one.test/", "https://two.test/"]);
        assert_eq!(loaded.tab_count(), 2);
    }

    #[test]
    fn a_window_closed_while_others_stay_leaves_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionStore::start(dir.path()).unwrap();
        let mut first = store.window();
        let mut second = store.window();
        first.update(session("https://one.test/"));
        second.update(session("https://two.test/"));
        first.forget();
        store.flush();
        assert_eq!(urls(&load(dir.path()).unwrap()), ["https://two.test/"]);
    }

    #[test]
    fn a_closed_window_names_its_profiles_for_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionStore::start(dir.path()).unwrap();
        let mut first = store.window();
        let mut second = store.window();
        let with_space = |name: &str| {
            let mut b = Browser::new("Personal");
            b.new_space(name);
            let profile = b.active_space().profile().unwrap();
            (SavedSession::capture(&b, &Sidebar::default()), profile)
        };
        let (kept, kept_profile) = with_space("Work");
        let (gone, gone_profile) = with_space("Trip");
        first.update(kept);
        second.update(gone);
        store.flush();
        assert!(load(dir.path()).unwrap().profiles_to_delete().is_empty());

        second.forget();
        store.flush();
        let mut saved = load(dir.path()).unwrap();
        assert_eq!(saved.profiles_to_delete(), [gone_profile]);
        // A profile a window still names is never deleted.
        saved.dropped_profiles.push(kept_profile);
        assert_eq!(saved.profiles_to_delete(), [gone_profile]);

        // Quitting drops nothing more.
        store.quitting();
        first.forget();
        store.flush();
        assert_eq!(
            load(dir.path()).unwrap().profiles_to_delete(),
            [gone_profile]
        );
    }

    #[test]
    fn windows_closing_as_the_app_quits_stay_saved() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionStore::start(dir.path()).unwrap();
        let mut first = store.window();
        let mut second = store.window();
        first.update(session("https://one.test/"));
        second.update(session("https://two.test/"));
        store.flush();
        store.quitting();
        first.forget();
        second.forget();
        drop((first, second));
        drop(store);
        assert_eq!(
            urls(&load(dir.path()).unwrap()),
            ["https://one.test/", "https://two.test/"]
        );
    }

    #[test]
    fn closing_the_last_window_keeps_it_until_another_saves() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionStore::start(dir.path()).unwrap();
        let mut only = store.window();
        only.update(session("https://one.test/"));
        // A change still waiting for its write is not lost by the close.
        only.update(session("https://latest.test/"));
        only.forget();
        store.flush();
        assert_eq!(urls(&load(dir.path()).unwrap()), ["https://latest.test/"]);

        // A private window kept the app open, then a new window opened.
        let mut next = store.window();
        next.update(session("https://new.test/"));
        store.flush();
        assert_eq!(urls(&load(dir.path()).unwrap()), ["https://new.test/"]);
    }

    /// The window of loss: a change reaches the disk at most [`MAX_DELAY`] after
    /// it was made, even while changes keep coming faster than [`QUIET`].
    #[test]
    fn steady_changes_reach_the_disk_within_the_max_delay() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionStore::start(dir.path()).unwrap();
        let mut window = store.window();
        let began = Instant::now();
        window.update(session("https://0.test/"));
        let mut n = 1;
        let on_disk = loop {
            std::thread::sleep(QUIET / 3);
            window.update(session(&format!("https://{n}.test/")));
            n += 1;
            if load(dir.path()).is_some() {
                break began.elapsed();
            }
            assert!(began.elapsed() < MAX_DELAY * 3, "never written");
        };
        assert!(
            on_disk < MAX_DELAY + Duration::from_millis(400),
            "first write after {on_disk:?}"
        );
    }
}
