//! Tailors on disk: one JSON file each in `<profile>/tailors/`, and the sites turned
//! off in `off.json` next to them.
//!
//! Files change only when the human or an agent changes a tailor, so writes are
//! synchronous. Each goes through [`tandem_durable::write`], which keeps the file
//! before as `<id>.json.bak`. A file that cannot be read falls back to it. After
//! every change the store tells its listener the new [`TailorSet`], so the engine
//! applies it at once.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tandem_core::tailor::{SitePattern, TailorSet};

use crate::{Body, MadeBy, Tailor, TailorsError, Waiting};

/// The folder inside the profile.
pub const DIR: &str = "tailors";

/// The file of sites turned off.
const OFF: &str = "off.json";

/// Called with the new set after every change.
pub type Listener = Arc<dyn Fn(TailorSet) + Send + Sync>;

#[derive(Debug, Default, Serialize, Deserialize)]
struct OffFile {
    off: Vec<SitePattern>,
}

/// The tailors in one profile.
pub struct TailorStore {
    dir: PathBuf,
    /// Serialises read-modify-write.
    lock: Mutex<()>,
    generation: AtomicU64,
    listener: Mutex<Option<Listener>>,
}

impl std::fmt::Debug for TailorStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TailorStore")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

impl TailorStore {
    /// The store in `<profile>/tailors/`. Nothing is read or made until it is used.
    #[must_use]
    pub fn open(profile: &Path) -> Self {
        Self {
            dir: profile.join(DIR),
            lock: Mutex::new(()),
            generation: AtomicU64::new(1),
            listener: Mutex::new(None),
        }
    }

    /// The folder the files live in.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Calls `listener` with the new set after every change.
    pub fn set_listener(&self, listener: Listener) {
        *self.listener.lock().unwrap_or_else(PoisonError::into_inner) = Some(listener);
    }

    /// Every tailor, sorted by first site, then name. A file that does not parse is
    /// skipped with a warning.
    ///
    /// # Errors
    /// The folder cannot be read.
    pub fn list(&self) -> Result<Vec<Tailor>, TailorsError> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => return Err(io(&self.dir, source)),
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let is_tailor = path.extension().is_some_and(|e| e == "json")
                && path.file_name().is_some_and(|n| n != OFF);
            if !is_tailor {
                continue;
            }
            match read::<Tailor>(&path) {
                Ok(tailor) => out.push(tailor),
                Err(error) => tracing::warn!(%error, "skipping a tailor file"),
            }
        }
        out.sort_by_cached_key(|t| (first_site(t), t.name().to_lowercase(), t.id.clone()));
        Ok(out)
    }

    /// The tailors whose sites match `url`'s page, in the order [`TailorStore::list`]
    /// gives.
    ///
    /// # Errors
    /// As [`TailorStore::list`].
    pub fn for_page(&self, url: &str) -> Result<Vec<Tailor>, TailorsError> {
        let on_page = |t: &Tailor| {
            let sites = t.live.iter().chain(t.waiting.iter().map(|w| &w.body));
            sites.flat_map(|b| &b.sites).any(|s| s.matches(url))
        };
        Ok(self.list()?.into_iter().filter(on_page).collect())
    }

    /// One tailor.
    ///
    /// # Errors
    /// [`TailorsError::Unknown`] if there is none, or the file cannot be read.
    pub fn get(&self, id: &str) -> Result<Tailor, TailorsError> {
        let path = self.path(id)?;
        match read(&path) {
            Err(TailorsError::Io { source, .. }) if source.kind() == ErrorKind::NotFound => {
                Err(TailorsError::Unknown(id.to_owned()))
            }
            other => other,
        }
    }

    /// Hands `body` to the human for review: a new tailor, or a change to `replaces`.
    /// Nothing new runs until [`TailorStore::approve`]. `at` is seconds since the Unix
    /// epoch.
    ///
    /// # Errors
    /// The body breaks a rule, `replaces` is unknown, or the file cannot be written.
    pub fn propose(
        &self,
        replaces: Option<&str>,
        body: Body,
        made_by: MadeBy,
        at: u64,
    ) -> Result<Tailor, TailorsError> {
        let waiting = Waiting {
            body: body.checked()?,
            made_by,
            at,
        };
        let tailor = {
            let _guard = self.guard();
            let tailor = match replaces {
                Some(id) => {
                    let mut tailor = self.get(id)?;
                    tailor.waiting = Some(waiting);
                    tailor
                }
                None => Tailor::new(uuid::Uuid::new_v4().to_string(), waiting),
            };
            self.write(&tailor)?;
            tailor
        };
        // Nothing new applies, but the chrome shows what waits.
        self.changed();
        Ok(tailor)
    }

    /// Approves what waits on `id`. It runs from now on.
    ///
    /// # Errors
    /// As [`TailorStore::get`], nothing waits, or the file cannot be written.
    pub fn approve(&self, id: &str) -> Result<Tailor, TailorsError> {
        self.update(id, Tailor::approve)
    }

    /// Drops what waits on `id`. A tailor that never ran goes with it. Returns the
    /// tailor left, if any.
    ///
    /// # Errors
    /// As [`TailorStore::get`], or the file cannot be written.
    pub fn discard(&self, id: &str) -> Result<Option<Tailor>, TailorsError> {
        let left = {
            let _guard = self.guard();
            let mut tailor = self.get(id)?;
            tailor.waiting = None;
            if tailor.live.is_none() {
                let path = self.path(id)?;
                tandem_durable::remove(&path).map_err(|e| io(&path, e))?;
                None
            } else {
                self.write(&tailor)?;
                Some(tailor)
            }
        };
        self.changed();
        Ok(left)
    }

    /// Turns a tailor on or off.
    ///
    /// # Errors
    /// As [`TailorStore::get`], or the file cannot be written.
    pub fn set_on(&self, id: &str, on: bool) -> Result<Tailor, TailorsError> {
        self.update(id, |t| {
            t.on = on;
            Ok(())
        })
    }

    /// Deletes a tailor.
    ///
    /// # Errors
    /// As [`TailorStore::get`].
    pub fn delete(&self, id: &str) -> Result<(), TailorsError> {
        {
            let _guard = self.guard();
            self.get(id)?;
            let path = self.path(id)?;
            tandem_durable::remove(&path).map_err(|e| io(&path, e))?;
        }
        self.changed();
        Ok(())
    }

    /// The sites where no tailor applies.
    ///
    /// # Errors
    /// The file cannot be read or does not parse.
    pub fn sites_off(&self) -> Result<Vec<SitePattern>, TailorsError> {
        match read::<OffFile>(&self.dir.join(OFF)) {
            Err(TailorsError::Io { source, .. }) if source.kind() == ErrorKind::NotFound => {
                Ok(Vec::new())
            }
            other => other.map(|f| f.off),
        }
    }

    /// Turns every tailor off on `site`, or back on.
    ///
    /// # Errors
    /// The file cannot be read or written.
    pub fn set_site_off(&self, site: &SitePattern, off: bool) -> Result<(), TailorsError> {
        {
            let _guard = self.guard();
            let mut sites = self.sites_off()?;
            sites.retain(|s| s != site);
            if off {
                sites.push(site.clone());
                sites.sort();
            }
            self.write_file(&self.dir.join(OFF), &OffFile { off: sites })?;
        }
        self.changed();
        Ok(())
    }

    /// What the engine applies now: every tailor on and approved, and the sites off.
    /// A file that cannot be read applies nothing, with a warning.
    #[must_use]
    pub fn active_set(&self) -> TailorSet {
        let tailors = self.list().unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read tailors");
            Vec::new()
        });
        let off = self.sites_off().unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read the sites with tailors off");
            Vec::new()
        });
        TailorSet {
            generation: self.generation.load(Ordering::SeqCst),
            tailors: tailors.iter().filter_map(Tailor::active).collect(),
            off,
        }
    }

    /// Tells the listener again, as after a change made by another process.
    pub fn touch(&self) {
        self.changed();
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Moves the generation on and tells the listener.
    fn changed(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        let listener = self
            .listener
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(listener) = listener {
            listener(self.active_set());
        }
    }

    fn update(
        &self,
        id: &str,
        change: impl FnOnce(&mut Tailor) -> Result<(), TailorsError>,
    ) -> Result<Tailor, TailorsError> {
        let tailor = {
            let _guard = self.guard();
            let mut tailor = self.get(id)?;
            change(&mut tailor)?;
            self.write(&tailor)?;
            tailor
        };
        self.changed();
        Ok(tailor)
    }

    /// The file for `id`. IDs come from agents, so only letters, digits and dashes.
    fn path(&self, id: &str) -> Result<PathBuf, TailorsError> {
        let ok = !id.is_empty() && id.len() <= 64;
        if !ok || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(TailorsError::Unknown(id.to_owned()));
        }
        Ok(self.dir.join(format!("{id}.json")))
    }

    fn write(&self, tailor: &Tailor) -> Result<(), TailorsError> {
        self.write_file(&self.path(&tailor.id)?, tailor)
    }

    fn write_file(&self, path: &Path, value: &impl Serialize) -> Result<(), TailorsError> {
        if !self.dir.exists() {
            fs::create_dir_all(&self.dir).map_err(|e| io(&self.dir, e))?;
            fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))
                .map_err(|e| io(&self.dir, e))?;
        }
        write_json(path, value)
    }
}

fn first_site(tailor: &Tailor) -> String {
    tailor
        .body()
        .and_then(|b| b.sites.first())
        .map(|s| s.host().trim_start_matches("www.").to_owned())
        .unwrap_or_default()
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), TailorsError> {
    let text = serde_json::to_vec_pretty(value).map_err(|e| TailorsError::Parse {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    tandem_durable::write(path, &text).map_err(|e| io(path, e))
}

/// Reads one file, or its backup if the file is damaged. A file read from its
/// backup is written back, so the tailor stays listed.
fn read<T: Serialize + for<'de> Deserialize<'de>>(path: &Path) -> Result<T, TailorsError> {
    let read = tandem_durable::read(path, |bytes| {
        serde_json::from_slice::<T>(bytes).map_err(|e| e.to_string())
    });
    match read.value {
        Some(value) => {
            if read.from_backup {
                tracing::warn!(file = %path.display(), "tailor file was damaged, using its backup");
                if let Err(error) = write_json(path, &value) {
                    tracing::warn!(%error, "could not restore a tailor file");
                }
            }
            Ok(value)
        }
        None if read.set_aside.is_empty() => Err(io(path, ErrorKind::NotFound.into())),
        None => Err(TailorsError::Parse {
            path: path.display().to_string(),
            message: "the file and its backup are damaged, both moved aside".to_owned(),
        }),
    }
}

fn io(path: &Path, source: std::io::Error) -> TailorsError {
    TailorsError::Io {
        path: path.display().to_string(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::tailor::RunAt;

    use super::*;

    fn body(name: &str, site: &str, css: &str) -> Body {
        Body {
            name: name.to_owned(),
            sites: vec![SitePattern::parse(site).unwrap()],
            css: css.to_owned(),
            js: None,
            run_at: RunAt::Ready,
        }
    }

    fn claude() -> MadeBy {
        MadeBy::Agent {
            name: "claude".to_owned(),
        }
    }

    #[test]
    fn a_damaged_tailor_file_falls_back_to_its_backup() {
        let dir = tempfile::tempdir().unwrap();
        let store = TailorStore::open(dir.path());
        let t = store
            .propose(None, body("A", "a.com", "a{}"), MadeBy::You, 1)
            .unwrap();
        store.approve(&t.id).unwrap();
        store.set_on(&t.id, false).unwrap();
        let path = store.dir().join(format!("{}.json", t.id));
        fs::write(&path, b"{\"id\":").unwrap();

        // Only the last change, turning it off, is lost.
        let listed = store.list().unwrap();
        assert_eq!(listed.len(), 1, "the tailor is not lost");
        assert!(listed[0].live.is_some() && listed[0].on);
        // It is written back, so it stays listed.
        assert_eq!(store.list().unwrap().len(), 1);
        assert_eq!(store.active_set().tailors.len(), 1);
    }

    #[test]
    fn a_deleted_tailor_never_comes_back_from_its_backup() {
        let dir = tempfile::tempdir().unwrap();
        let store = TailorStore::open(dir.path());
        let t = store
            .propose(None, body("A", "a.com", "a{}"), MadeBy::You, 1)
            .unwrap();
        store.approve(&t.id).unwrap();
        store.delete(&t.id).unwrap();
        assert!(matches!(store.get(&t.id), Err(TailorsError::Unknown(_))));
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn damaged_sites_off_fall_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = TailorStore::open(dir.path());
        let a = SitePattern::parse("a.com").unwrap();
        let b = SitePattern::parse("b.com").unwrap();
        store.set_site_off(&a, true).unwrap();
        store.set_site_off(&b, true).unwrap();
        fs::write(store.dir().join(OFF), b"{").unwrap();
        assert_eq!(store.sites_off().unwrap(), vec![a]);
    }

    #[test]
    fn a_proposal_waits_until_approved() {
        let dir = tempfile::tempdir().unwrap();
        let store = TailorStore::open(dir.path());
        let shorts = body("Hide Shorts", "www.youtube.com", "a{}");
        let tailor = store.propose(None, shorts, claude(), 1).unwrap();
        assert!(store.active_set().tailors.is_empty());
        assert_eq!(store.list().unwrap().len(), 1);
        store.approve(&tailor.id).unwrap();
        let set = store.active_set();
        assert_eq!(set.tailors.len(), 1);
        assert_eq!(set.matching("https://www.youtube.com/").len(), 1);
    }

    #[test]
    fn every_change_tells_the_listener() {
        let dir = tempfile::tempdir().unwrap();
        let store = TailorStore::open(dir.path());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        store.set_listener(Arc::new(move |set: TailorSet| {
            sink.lock()
                .unwrap()
                .push((set.generation, set.tailors.len(), set.off.len()));
        }));
        let t = store
            .propose(None, body("A", "a.com", "a{}"), MadeBy::You, 1)
            .unwrap();
        store.approve(&t.id).unwrap();
        store.set_on(&t.id, false).unwrap();
        let site = SitePattern::parse("a.com").unwrap();
        store.set_site_off(&site, true).unwrap();
        store.delete(&t.id).unwrap();
        let seen = seen.lock().unwrap().clone();
        assert_eq!(
            seen,
            [(2, 0, 0), (3, 1, 0), (4, 0, 0), (5, 0, 1), (6, 0, 1)]
        );
    }

    #[test]
    fn discarding_a_new_tailor_removes_it_and_a_change_keeps_the_old() {
        let dir = tempfile::tempdir().unwrap();
        let store = TailorStore::open(dir.path());
        let t = store
            .propose(None, body("A", "a.com", "a{}"), claude(), 1)
            .unwrap();
        assert!(store.discard(&t.id).unwrap().is_none());
        assert!(store.list().unwrap().is_empty());
        let t = store
            .propose(None, body("A", "a.com", "a{}"), MadeBy::You, 1)
            .unwrap();
        store.approve(&t.id).unwrap();
        store
            .propose(Some(&t.id), body("A", "a.com", "b{}"), claude(), 2)
            .unwrap();
        assert_eq!(store.active_set().tailors[0].css, "a{}");
        let kept = store.discard(&t.id).unwrap().unwrap();
        assert_eq!(kept.live.unwrap().css, "a{}");
        assert!(!store.get(&t.id).unwrap().is_waiting());
    }

    #[test]
    fn sites_off_take_tailors_off_their_pages() {
        let dir = tempfile::tempdir().unwrap();
        let store = TailorStore::open(dir.path());
        let t = store
            .propose(None, body("A", "*.a.com", "a{}"), MadeBy::You, 1)
            .unwrap();
        store.approve(&t.id).unwrap();
        let www = SitePattern::parse("www.a.com").unwrap();
        store.set_site_off(&www, true).unwrap();
        assert_eq!(store.sites_off().unwrap(), std::slice::from_ref(&www));
        assert!(store.active_set().matching("https://www.a.com/").is_empty());
        assert_eq!(store.active_set().matching("https://m.a.com/").len(), 1);
        store.set_site_off(&www, false).unwrap();
        assert!(store.sites_off().unwrap().is_empty());
        assert_eq!(store.list().unwrap().len(), 1, "off.json is not a tailor");
    }

    #[test]
    fn ids_cannot_reach_outside_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let store = TailorStore::open(dir.path());
        for id in ["../x", "a/b", "", "off"] {
            assert!(store.get(id).is_err(), "{id}");
        }
        assert!(
            store
                .propose(Some("../../x"), body("A", "a.com", "a{}"), claude(), 1)
                .is_err()
        );
    }

    #[test]
    fn a_page_lists_its_tailors_waiting_or_not() {
        let dir = tempfile::tempdir().unwrap();
        let store = TailorStore::open(dir.path());
        store
            .propose(None, body("B", "www.b.com", "a{}"), claude(), 1)
            .unwrap();
        let a = store
            .propose(None, body("A", "a.com", "a{}"), MadeBy::You, 1)
            .unwrap();
        store.approve(&a.id).unwrap();
        let names: Vec<String> = store
            .list()
            .unwrap()
            .iter()
            .map(|t| t.name().to_owned())
            .collect();
        assert_eq!(names, ["A", "B"]);
        let on_b = store.for_page("https://www.b.com/x").unwrap();
        assert_eq!(on_b.len(), 1);
        assert!(on_b[0].is_waiting());
    }
}
