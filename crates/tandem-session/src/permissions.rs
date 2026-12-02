//! Site permissions the human granted or refused, per origin.
//!
//! Decisions live in `<profile>/permissions.json`: a format version and a map from
//! origin (`https://meet.google.com`) to permission to decision. The file is small and
//! changes only when the human answers a prompt, so every change writes it at once.
//! Pages with an opaque origin, such as `data:` URLs, are never remembered.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tandem_core::{Decision, SitePermission};
use url::Url;

use crate::SessionError;

/// File name inside the profile.
const FILE: &str = "permissions.json";

/// Current on-disk format version.
const FORMAT_VERSION: u32 = 1;

type Sites = BTreeMap<String, BTreeMap<SitePermission, Decision>>;

#[derive(Debug, Serialize, Deserialize)]
struct PermissionFile {
    version: u32,
    sites: Sites,
}

/// The serialized origin of a URL, such as `https://meet.google.com`, or `None` for an
/// opaque origin that cannot be remembered.
#[must_use]
pub fn origin_of(url: &str) -> Option<String> {
    let origin = Url::parse(url).ok()?.origin();
    origin.is_tuple().then(|| origin.ascii_serialization())
}

/// Per-origin permission decisions. Thread safe.
#[derive(Debug, Default)]
pub struct SitePermissions {
    sites: Mutex<Sites>,
    path: Option<PathBuf>,
}

impl SitePermissions {
    /// A store kept in memory only.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads the decisions saved in `profile`. A missing file is an empty store.
    ///
    /// # Errors
    /// [`SessionError::Io`] if the file cannot be read, [`SessionError::Json`] if it is
    /// not valid, or [`SessionError::UnknownVersion`].
    pub fn open(profile: &Path) -> Result<Self, SessionError> {
        let path = profile.join(FILE);
        let sites = match fs::read(&path) {
            Ok(bytes) => {
                let file: PermissionFile =
                    serde_json::from_slice(&bytes).map_err(SessionError::Json)?;
                if file.version != FORMAT_VERSION {
                    return Err(SessionError::UnknownVersion(file.version));
                }
                file.sites
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Sites::new(),
            Err(source) => return Err(SessionError::Io { path, source }),
        };
        Ok(Self {
            sites: Mutex::new(sites),
            path: Some(path),
        })
    }

    /// The saved decision for `origin`, if the human made one.
    #[must_use]
    pub fn get(&self, origin: &str, permission: SitePermission) -> Option<Decision> {
        self.lock()
            .get(origin)
            .and_then(|p| p.get(&permission))
            .copied()
    }

    /// Every saved decision for `origin`.
    #[must_use]
    pub fn for_origin(&self, origin: &str) -> HashMap<SitePermission, Decision> {
        self.lock()
            .get(origin)
            .map(|p| p.iter().map(|(k, v)| (*k, *v)).collect())
            .unwrap_or_default()
    }

    /// Remembers decisions for `origin` and saves the file.
    ///
    /// # Errors
    /// [`SessionError::Io`] if the file cannot be written. The decisions stay in
    /// memory either way.
    pub fn set(
        &self,
        origin: &str,
        decisions: impl IntoIterator<Item = (SitePermission, Decision)>,
    ) -> Result<(), SessionError> {
        let snapshot = {
            let mut sites = self.lock();
            let site = sites.entry(origin.to_owned()).or_default();
            site.extend(decisions);
            sites.clone()
        };
        self.save(snapshot)
    }

    /// Forgets one decision for `origin`, so the default applies again, and saves the
    /// file.
    ///
    /// # Errors
    /// Same as [`SitePermissions::set`].
    pub fn remove(&self, origin: &str, permission: SitePermission) -> Result<(), SessionError> {
        let snapshot = {
            let mut sites = self.lock();
            if let Some(site) = sites.get_mut(origin) {
                site.remove(&permission);
                if site.is_empty() {
                    sites.remove(origin);
                }
            }
            sites.clone()
        };
        self.save(snapshot)
    }

    /// Forgets every decision for `origin` and saves the file.
    ///
    /// # Errors
    /// Same as [`SitePermissions::set`].
    pub fn clear(&self, origin: &str) -> Result<(), SessionError> {
        let snapshot = {
            let mut sites = self.lock();
            sites.remove(origin);
            sites.clone()
        };
        self.save(snapshot)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Sites> {
        self.sites.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, sites: Sites) -> Result<(), SessionError> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let io = |path: &Path| {
            let path = path.to_owned();
            move |source| SessionError::Io { path, source }
        };
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(io(dir))?;
        }
        let file = PermissionFile {
            version: FORMAT_VERSION,
            sites,
        };
        let json = serde_json::to_vec_pretty(&file).map_err(SessionError::Json)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(io(&tmp))?;
        fs::rename(&tmp, path).map_err(io(path))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_drop_path_and_keep_port() {
        assert_eq!(
            origin_of("https://meet.google.com/abc-defg?x=1").as_deref(),
            Some("https://meet.google.com")
        );
        assert_eq!(
            origin_of("http://localhost:8080/a").as_deref(),
            Some("http://localhost:8080")
        );
        assert_eq!(origin_of("data:text/html,hi"), None);
        assert_eq!(origin_of("not a url"), None);
    }

    #[test]
    fn decisions_persist_per_origin() {
        let dir = tempfile::tempdir().unwrap();
        let site = "https://meet.google.com";
        {
            let store = SitePermissions::open(dir.path()).unwrap();
            assert_eq!(store.get(site, SitePermission::Camera), None);
            store
                .set(
                    site,
                    [
                        (SitePermission::Camera, Decision::Allow),
                        (SitePermission::Location, Decision::Deny),
                    ],
                )
                .unwrap();
        }
        let store = SitePermissions::open(dir.path()).unwrap();
        assert_eq!(
            store.get(site, SitePermission::Camera),
            Some(Decision::Allow)
        );
        assert_eq!(
            store.get(site, SitePermission::Location),
            Some(Decision::Deny)
        );
        assert_eq!(
            store.get("https://other.example", SitePermission::Camera),
            None
        );
        assert_eq!(store.for_origin(site).len(), 2);

        store.clear(site).unwrap();
        let store = SitePermissions::open(dir.path()).unwrap();
        assert!(store.for_origin(site).is_empty());
    }

    #[test]
    fn a_later_answer_replaces_an_earlier_one() {
        let store = SitePermissions::new();
        let site = "https://a.example";
        store
            .set(site, [(SitePermission::Microphone, Decision::Deny)])
            .unwrap();
        store
            .set(site, [(SitePermission::Microphone, Decision::Allow)])
            .unwrap();
        assert_eq!(
            store.get(site, SitePermission::Microphone),
            Some(Decision::Allow)
        );
    }

    #[test]
    fn removing_one_decision_keeps_the_others() {
        let store = SitePermissions::new();
        let site = "https://news.example";
        store
            .set(
                site,
                [
                    (SitePermission::Ads, Decision::Allow),
                    (SitePermission::Camera, Decision::Deny),
                ],
            )
            .unwrap();
        store.remove(site, SitePermission::Ads).unwrap();
        assert_eq!(store.get(site, SitePermission::Ads), None);
        assert_eq!(
            store.get(site, SitePermission::Camera),
            Some(Decision::Deny)
        );
        store.remove(site, SitePermission::Camera).unwrap();
        assert!(store.for_origin(site).is_empty());
    }

    #[test]
    fn the_ads_override_saves_as_ads() {
        let dir = tempfile::tempdir().unwrap();
        let store = SitePermissions::open(dir.path()).unwrap();
        store
            .set(
                "https://news.example",
                [(SitePermission::Ads, Decision::Allow)],
            )
            .unwrap();
        let text = fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(text.contains(r#""ads": "allow""#), "{text}");
    }

    #[test]
    fn unknown_versions_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE), r#"{"version":99,"sites":{}}"#).unwrap();
        assert!(matches!(
            SitePermissions::open(dir.path()),
            Err(SessionError::UnknownVersion(99))
        ));
    }
}
