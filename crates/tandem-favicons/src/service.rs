//! Background threads that serve site icons from the cache and fetch the rest.
//!
//! [`IconService::request`] never blocks. One thread reads the cache and hands
//! back what it holds at once. Origins with no entry, or a stale one, go on to a
//! small pool of fetch threads, so at most [`FETCHERS`] sites are asked at a time.
//! Each origin is looked up once per run.

use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::cache::{DiskCache, Entry, is_stale, next_entry, origin_key};
use crate::fetch::Fetcher;
use crate::variants::{SiteIcon, Tiles};

/// Most sites fetched at once.
pub const FETCHERS: usize = 3;

/// Called on a worker thread with an origin key and its icons, each time they
/// are read from the cache or a fetch finds new ones.
pub type Deliver = Arc<dyn Fn(String, SiteIcon) + Send + Sync>;

/// A lookup or fetch job: origin key, a page on it, and what the cache held.
struct Job {
    key: String,
    page: String,
    old: Option<Entry>,
}

/// Site icons, served from the cache and fetched in the background.
pub struct IconService {
    lookups: Sender<Job>,
    asked: Mutex<HashSet<String>>,
}

impl IconService {
    /// Starts the threads, with the cache in `profile`. `tiles` are the colors
    /// icons sit on, so each appearance gets an icon that reads.
    #[must_use]
    pub fn start(profile: &Path, tiles: Tiles, deliver: Deliver) -> Self {
        let cache = DiskCache::new(profile);
        let (lookups, lookup_rx) = mpsc::channel::<Job>();
        let (fetches, fetch_rx) = mpsc::channel::<Job>();
        let fetch_rx = Arc::new(Mutex::new(fetch_rx));
        for n in 0..FETCHERS {
            let (cache, rx, deliver) = (cache.clone(), Arc::clone(&fetch_rx), Arc::clone(&deliver));
            spawn(&format!("tandem-favicon-fetch-{n}"), move || {
                fetch_loop(&cache, &rx, &tiles, &deliver);
            });
        }
        spawn("tandem-favicon-cache", move || {
            for job in lookup_rx {
                if let Some(job) = lookup(&cache, job, now(), &deliver) {
                    // The fetchers outlive this thread, so a send only fails if
                    // none could start. Cached icons still show.
                    let _ = fetches.send(job);
                }
            }
        });
        Self {
            lookups,
            asked: Mutex::new(HashSet::new()),
        }
    }

    /// Asks for the icon of `page`'s site. Returns its origin key, or `None` for
    /// pages that have no site icon, such as `about:` pages. Asking again for an
    /// origin already asked does nothing.
    pub fn request(&self, page: &str) -> Option<String> {
        let key = origin_key(page)?;
        let new = self
            .asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.clone());
        if new {
            let job = Job {
                key: key.clone(),
                page: page.to_owned(),
                old: None,
            };
            if self.lookups.send(job).is_err() {
                tracing::warn!("favicon cache thread is gone");
            }
        }
        Some(key)
    }
}

/// Reads one origin from the cache and delivers its icon if it has one. Returns
/// the job to fetch when the entry is missing or stale.
fn lookup(cache: &DiskCache, mut job: Job, now: u64, deliver: &Deliver) -> Option<Job> {
    let entry = cache.load(&job.key);
    if let Some(icon) = entry.as_ref().and_then(|e| e.icon.clone()) {
        deliver(job.key.clone(), icon);
    }
    let fetch = entry.as_ref().is_none_or(|e| is_stale(&e.meta, now));
    job.old = entry;
    fetch.then_some(job)
}

fn fetch_loop(cache: &DiskCache, rx: &Mutex<Receiver<Job>>, tiles: &Tiles, deliver: &Deliver) {
    let fetcher = match Fetcher::new() {
        Ok(f) => f,
        Err(error) => {
            tracing::warn!(%error, "site icons will not be fetched");
            return;
        }
    };
    loop {
        // Hold the lock only to take a job, so fetches run side by side.
        let job = rx.lock().unwrap_or_else(PoisonError::into_inner).recv();
        let Ok(job) = job else { return };
        let outcome = fetcher.site_icon(&job.page, tiles);
        let Some(entry) = next_entry(job.old.as_ref(), outcome, now()) else {
            continue;
        };
        if let Err(error) = cache.store(&job.key, &entry) {
            tracing::warn!(%error, key = %job.key, "could not cache a site icon");
        }
        let old_icon = job.old.as_ref().and_then(|e| e.icon.as_ref());
        if let Some(icon) = entry.icon
            && old_icon != Some(&icon)
        {
            deliver(job.key, icon);
        }
    }
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(error) = std::thread::Builder::new().name(name.to_owned()).spawn(f) {
        tracing::error!(%error, name, "could not start a favicon thread");
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::{Meta, Outcome, REFRESH_FOUND_SECS};

    fn recorder() -> (Deliver, Arc<Mutex<Vec<String>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let deliver: Deliver = Arc::new(move |key, _| log.lock().unwrap().push(key));
        (deliver, seen)
    }

    fn job(key: &str) -> Job {
        Job {
            key: key.to_owned(),
            page: format!("https://{key}/"),
            old: None,
        }
    }

    #[test]
    fn a_fresh_icon_is_delivered_without_a_fetch() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = DiskCache::new(dir.path());
        let entry = next_entry(
            None,
            Outcome::Found(SiteIcon::single(Arc::from(&b"png"[..]))),
            100,
        )
        .unwrap();
        cache.store("k", &entry)?;
        let (deliver, seen) = recorder();
        assert!(lookup(&cache, job("k"), 200, &deliver).is_none());
        assert_eq!(*seen.lock().unwrap(), ["k"]);
        Ok(())
    }

    #[test]
    fn a_stale_icon_shows_and_is_fetched_again() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = DiskCache::new(dir.path());
        let entry = next_entry(
            None,
            Outcome::Found(SiteIcon::single(Arc::from(&b"png"[..]))),
            100,
        )
        .unwrap();
        cache.store("k", &entry)?;
        let (deliver, seen) = recorder();
        let again = lookup(&cache, job("k"), 100 + REFRESH_FOUND_SECS, &deliver);
        assert_eq!(again.and_then(|j| j.old), Some(entry));
        assert_eq!(seen.lock().unwrap().len(), 1);
        Ok(())
    }

    #[test]
    fn unknown_and_recently_missing_origins() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = DiskCache::new(dir.path());
        let (deliver, seen) = recorder();
        assert!(lookup(&cache, job("new"), 1, &deliver).is_some());
        let missing = Entry {
            meta: Meta {
                version: 2,
                fetched: 1,
                found: false,
                dark: false,
            },
            icon: None,
        };
        cache.store("gone", &missing)?;
        assert!(lookup(&cache, job("gone"), 2, &deliver).is_none());
        assert!(seen.lock().unwrap().is_empty());
        Ok(())
    }

    #[test]
    fn each_origin_is_asked_once() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let (deliver, _) = recorder();
        let tiles = Tiles {
            light: [240, 237, 229],
            dark: [32, 31, 28],
        };
        let service = IconService::start(dir.path(), tiles, deliver);
        // Already in the cache as missing, so no thread goes to the network.
        let missing = next_entry(None, Outcome::Missing, now()).unwrap();
        DiskCache::new(dir.path()).store("https_a.test", &missing)?;
        assert_eq!(
            service.request("https://a.test/x").as_deref(),
            Some("https_a.test")
        );
        assert_eq!(
            service.request("https://a.test/y").as_deref(),
            Some("https_a.test")
        );
        assert_eq!(service.request("about:blank"), None);
        assert_eq!(service.asked.lock().unwrap().len(), 1);
        Ok(())
    }
}
