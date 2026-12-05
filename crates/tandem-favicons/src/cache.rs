//! The icon cache in `<profile>/favicons/`, one entry per origin.
//!
//! Each origin has `<key>.json`, when it was last fetched and whether an icon was
//! found, `<key>.icon`, the icon's bytes, and `<key>.dark.icon` when the site
//! has a different icon for dark tiles. Writes go through a temporary file
//! and a rename, so a crash never leaves half an entry.
//!
//! `<key>.seen.icon` is apart from all that: the favicon a page of the origin
//! last showed in an Essential or pinned tab. Fetches never touch it and it
//! never goes stale, so a tile keeps its icon across relaunches even when the
//! site hides its icon behind a sign in.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::FaviconsError;
use crate::variants::SiteIcon;

/// Directory inside the profile.
pub const DIR_NAME: &str = "favicons";
/// Version of the entry file. Entries of another version are fetched again.
/// Version 2 added the dark icon.
const VERSION: u32 = 2;
/// A found icon is checked again after a week.
pub const REFRESH_FOUND_SECS: u64 = 7 * 24 * 60 * 60;
/// A site with no icon is asked again after a day.
pub const RETRY_MISSING_SECS: u64 = 24 * 60 * 60;

/// Cache key for a page's origin: scheme, host and port, safe as a file name.
/// `None` for pages that are not http or https.
#[must_use]
pub fn origin_key(page: &str) -> Option<String> {
    let url = Url::parse(page).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let mut key = format!("{}_{host}", url.scheme());
    if let Some(port) = url.port() {
        key.push_str(&format!("_{port}"));
    }
    // IPv6 hosts carry brackets and colons. Keep file names plain.
    Some(
        key.chars()
            .map(|c| match c {
                'a'..='z' | '0'..='9' | '.' | '-' | '_' => c,
                _ => '_',
            })
            .collect(),
    )
}

/// What the cache knows about one origin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meta {
    /// Entry format version.
    pub version: u32,
    /// Unix seconds of the last fetch that reached the site.
    pub fetched: u64,
    /// Whether `<key>.icon` holds an icon.
    pub found: bool,
    /// Whether `<key>.dark.icon` holds a dark icon.
    #[serde(default)]
    pub dark: bool,
}

/// One cached origin: its meta and its icons, if found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// When and what was fetched.
    pub meta: Meta,
    /// The icons.
    pub icon: Option<SiteIcon>,
}

/// How one fetch went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// An icon was found.
    Found(SiteIcon),
    /// The site answered, but no candidate was an icon.
    Missing,
    /// The site could not be reached. Says nothing about its icon.
    Failed,
}

/// True when `entry` should be fetched again at `now` (Unix seconds).
#[must_use]
pub fn is_stale(meta: &Meta, now: u64) -> bool {
    let wait = if meta.found {
        REFRESH_FOUND_SECS
    } else {
        RETRY_MISSING_SECS
    };
    // A fetch time in the future means the clock moved. Fetch again.
    meta.version != VERSION || meta.fetched > now || now - meta.fetched >= wait
}

/// The entry to store after a fetch, or `None` to leave the cache alone. A known
/// icon is kept when a refresh fails or finds nothing, so a flaky site never
/// loses its icon; only its fetch time moves on.
#[must_use]
pub fn next_entry(old: Option<&Entry>, outcome: Outcome, now: u64) -> Option<Entry> {
    let kept = old.and_then(|e| e.icon.clone());
    let icon = match outcome {
        Outcome::Found(bytes) => Some(bytes),
        Outcome::Missing => kept,
        Outcome::Failed => Some(kept?),
    };
    Some(Entry {
        meta: Meta {
            version: VERSION,
            fetched: now,
            found: icon.is_some(),
            dark: icon.as_ref().is_some_and(|i| i.dark.is_some()),
        },
        icon,
    })
}

/// The cache directory and its entries.
#[derive(Debug, Clone)]
pub struct DiskCache {
    dir: PathBuf,
}

impl DiskCache {
    /// The cache inside `profile`. The directory is made on the first write.
    #[must_use]
    pub fn new(profile: &Path) -> Self {
        Self {
            dir: profile.join(DIR_NAME),
        }
    }

    /// The entry for `key`, if one was stored and reads back whole.
    #[must_use]
    pub fn load(&self, key: &str) -> Option<Entry> {
        let meta: Meta = serde_json::from_slice(&std::fs::read(self.meta_path(key)).ok()?).ok()?;
        let read = |path: PathBuf| std::fs::read(path).ok().map(Arc::<[u8]>::from);
        let icon = if meta.found {
            let dark = if meta.dark {
                Some(read(self.dark_path(key))?)
            } else {
                None
            };
            Some(SiteIcon {
                icon: read(self.icon_path(key))?,
                dark,
            })
        } else {
            None
        };
        Some(Entry { meta, icon })
    }

    /// Stores `entry` for `key`.
    ///
    /// # Errors
    ///
    /// When the directory or a file cannot be written.
    pub fn store(&self, key: &str, entry: &Entry) -> Result<(), FaviconsError> {
        std::fs::create_dir_all(&self.dir)?;
        // The icons first: meta that says "found" never points at a missing file.
        let icon = entry.icon.as_ref();
        put(&self.icon_path(key), icon.map(|i| &*i.icon))?;
        put(&self.dark_path(key), icon.and_then(|i| i.dark.as_deref()))?;
        write_atomic(&self.meta_path(key), &serde_json::to_vec(&entry.meta)?)
    }

    /// The favicon a page of `key`'s origin last showed, if one was kept.
    #[must_use]
    pub fn load_seen(&self, key: &str) -> Option<Arc<[u8]>> {
        std::fs::read(self.seen_path(key)).ok().map(Arc::from)
    }

    /// Keeps `icon` as the favicon a page of `key`'s origin showed.
    ///
    /// # Errors
    ///
    /// When the directory or the file cannot be written.
    pub fn store_seen(&self, key: &str, icon: &[u8]) -> Result<(), FaviconsError> {
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(&self.seen_path(key), icon)
    }

    fn seen_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.seen.icon"))
    }

    fn dark_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.dark.icon"))
    }

    fn meta_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.json"))
    }

    fn icon_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.icon"))
    }
}

/// Writes `bytes` to `path`, or removes the file for `None`.
fn put(path: &Path, bytes: Option<&[u8]>) -> Result<(), FaviconsError> {
    match bytes {
        Some(bytes) => write_atomic(path, bytes),
        None => match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        },
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), FaviconsError> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(fetched: u64) -> Entry {
        Entry {
            meta: Meta {
                version: VERSION,
                fetched,
                found: true,
                dark: false,
            },
            icon: Some(SiteIcon::single(Arc::from(&b"icon"[..]))),
        }
    }

    #[test]
    fn keys_are_per_origin_and_file_safe() {
        assert_eq!(
            origin_key("https://Mail.Google.com/a/b?c").as_deref(),
            Some("https_mail.google.com")
        );
        assert_eq!(
            origin_key("https://mail.google.com/x"),
            origin_key("https://mail.google.com/")
        );
        assert_eq!(
            origin_key("http://localhost:8123/").as_deref(),
            Some("http_localhost_8123")
        );
        assert_eq!(
            origin_key("http://[::1]:80/").as_deref(),
            Some("http____1_")
        );
        assert_ne!(origin_key("http://a.test/"), origin_key("https://a.test/"));
        assert_eq!(origin_key("about:blank"), None);
        assert_eq!(origin_key("file:///tmp/a.html"), None);
        assert_eq!(origin_key("not a url"), None);
    }

    #[test]
    fn freshness() {
        let day = RETRY_MISSING_SECS;
        let mut meta = found(1000).meta;
        assert!(!is_stale(&meta, 1000 + day));
        assert!(is_stale(&meta, 1000 + REFRESH_FOUND_SECS));
        assert!(is_stale(&meta, 10), "clock moved back");
        meta.found = false;
        assert!(!is_stale(&meta, 1000 + day - 1));
        assert!(is_stale(&meta, 1000 + day));
        meta.version = 0;
        assert!(is_stale(&meta, 1000));
    }

    #[test]
    fn a_failed_or_empty_refresh_keeps_the_icon() {
        let old = found(5);
        let kept = next_entry(Some(&old), Outcome::Failed, 9).unwrap();
        assert_eq!((kept.icon, kept.meta.fetched), (old.icon.clone(), 9));
        let kept = next_entry(Some(&old), Outcome::Missing, 9).unwrap();
        assert!(kept.meta.found);
        let new = SiteIcon::single(Arc::from(&b"new"[..]));
        let got = next_entry(Some(&old), Outcome::Found(new.clone()), 9).unwrap();
        assert_eq!(got.icon, Some(new));
    }

    #[test]
    fn without_an_icon_only_a_real_answer_is_stored() {
        assert_eq!(next_entry(None, Outcome::Failed, 9), None);
        let missing = next_entry(None, Outcome::Missing, 9).unwrap();
        assert!(!missing.meta.found);
        assert_eq!(missing.icon, None);
    }

    #[test]
    fn a_seen_icon_outlives_fetched_entries() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = DiskCache::new(dir.path());
        assert_eq!(cache.load_seen("k"), None);
        cache.store_seen("k", b"page")?;
        let missing = next_entry(None, Outcome::Missing, 9).unwrap();
        cache.store("k", &missing)?;
        assert_eq!(cache.load_seen("k").as_deref(), Some(&b"page"[..]));
        assert_eq!(cache.load("k").and_then(|e| e.icon), None);
        cache.store_seen("k", b"newer")?;
        assert_eq!(cache.load_seen("k").as_deref(), Some(&b"newer"[..]));
        Ok(())
    }

    #[test]
    fn store_and_load_round_trip() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = DiskCache::new(dir.path());
        assert_eq!(cache.load("https_a.test"), None);
        let entry = found(42);
        cache.store("https_a.test", &entry)?;
        assert_eq!(cache.load("https_a.test"), Some(entry));
        let missing = next_entry(None, Outcome::Missing, 50).unwrap();
        cache.store("https_a.test", &missing)?;
        assert_eq!(cache.load("https_a.test"), Some(missing));
        assert!(!dir.path().join(DIR_NAME).join("https_a.test.icon").exists());
        Ok(())
    }

    #[test]
    fn a_dark_icon_round_trips_and_is_removed_with_it() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = DiskCache::new(dir.path());
        let icon = SiteIcon {
            icon: Arc::from(&b"light"[..]),
            dark: Some(Arc::from(&b"dark"[..])),
        };
        let entry = next_entry(None, Outcome::Found(icon), 7).unwrap();
        assert!(entry.meta.dark);
        cache.store("k", &entry)?;
        assert_eq!(cache.load("k"), Some(entry));
        let single = next_entry(
            None,
            Outcome::Found(SiteIcon::single(Arc::from(&b"x"[..]))),
            8,
        );
        cache.store("k", &single.clone().unwrap())?;
        assert_eq!(cache.load("k"), single);
        assert!(!dir.path().join(DIR_NAME).join("k.dark.icon").exists());
        Ok(())
    }

    #[test]
    fn version_one_entries_are_fetched_again() {
        let meta: Meta = serde_json::from_str(r#"{"version":1,"fetched":5,"found":true}"#).unwrap();
        assert!(!meta.dark);
        assert!(is_stale(&meta, 6));
    }

    #[test]
    fn a_found_entry_without_its_icon_reads_as_none() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = DiskCache::new(dir.path());
        cache.store("k", &found(1))?;
        std::fs::remove_file(dir.path().join(DIR_NAME).join("k.icon"))?;
        assert_eq!(cache.load("k"), None);
        Ok(())
    }
}
