//! Background threads that serve site icons from the cache and fetch the rest.
//!
//! [`IconService::request`] never blocks. One thread reads the cache and hands
//! back what it holds at once. Origins with no entry, or a stale one, go on to a
//! small pool of fetch threads, so at most [`FETCHERS`] sites are asked at a time.
//! Each origin is looked up once per run. [`IconService::request_first`] puts a
//! site someone is looking at now ahead of the rest. [`IconService::remember`] keeps the
//! favicon a page showed, written on the cache thread so the caller never waits
//! on the disk.

use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::cache::{DiskCache, Entry, is_stale, next_entry, origin_key};
use crate::fetch::Fetcher;
use crate::queue::FetchQueue;
use crate::variants::{SiteIcon, Tiles};

/// Most sites fetched at once.
pub const FETCHERS: usize = 6;

/// Called on a worker thread with an origin key and its icons, each time they
/// are read from the cache or a fetch finds new ones.
pub type Deliver = Arc<dyn Fn(String, Arrived) + Send + Sync>;

/// Icons for one origin, as they come in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arrived {
    /// The site's icons, fetched or read from the cache.
    Site(SiteIcon),
    /// The favicon a page of the origin last showed, kept by
    /// [`IconService::remember`].
    Seen(Arc<[u8]>),
}

/// Work for the cache thread, done in the order sent.
enum Task {
    /// Read an origin and fetch it when missing or stale, ahead of the rest
    /// when `first`.
    Lookup { job: Job, first: bool },
    /// Move an origin already asked ahead of the rest.
    Promote(String),
    /// Keep the favicon a page showed.
    Remember { key: String, icon: Arc<[u8]> },
}

/// A lookup or fetch job: origin key, a page on it, and what the cache held.
struct Job {
    key: String,
    page: String,
    old: Option<Entry>,
}

/// Site icons, served from the cache and fetched in the background.
pub struct IconService {
    lookups: Sender<Task>,
    asked: Mutex<HashSet<String>>,
}

impl IconService {
    /// Starts the threads, with the cache in `profile`. `tiles` are the colors
    /// icons sit on, so each appearance gets an icon that reads.
    #[must_use]
    pub fn start(profile: &Path, tiles: Tiles, deliver: Deliver) -> Self {
        let cache = DiskCache::new(profile);
        let (lookups, lookup_rx) = mpsc::channel::<Task>();
        let fetches = Arc::new(FetchQueue::<Job>::new());
        for n in 0..FETCHERS {
            let (cache, queue, deliver) =
                (cache.clone(), Arc::clone(&fetches), Arc::clone(&deliver));
            spawn(&format!("tandem-favicon-fetch-{n}"), move || {
                fetch_loop(&cache, &queue, &tiles, &deliver);
            });
        }
        spawn("tandem-favicon-cache", move || {
            for task in lookup_rx {
                match task {
                    Task::Lookup { job, first } => {
                        if let Some(job) = lookup(&cache, job, now(), &deliver) {
                            fetches.push(job.key.clone(), job, first);
                        }
                    }
                    // Lookups run in the order sent, so an earlier lookup of
                    // this origin is already queued, or fetched.
                    Task::Promote(key) => fetches.promote(&key),
                    Task::Remember { key, icon } => {
                        if let Err(error) = cache.store_seen(&key, &icon) {
                            tracing::warn!(%error, %key, "could not keep a page's favicon");
                        }
                    }
                }
            }
            // The service is gone, so the fetchers stop once the queue is empty.
            fetches.close();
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
        self.ask(page, false)
    }

    /// Like [`request`](Self::request), but the site is fetched ahead of those
    /// asked before, even when it was asked already and still waits. For icons
    /// someone is looking at now.
    pub fn request_first(&self, page: &str) -> Option<String> {
        self.ask(page, true)
    }

    fn ask(&self, page: &str, first: bool) -> Option<String> {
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
            self.send(Task::Lookup { job, first });
        } else if first {
            self.send(Task::Promote(key.clone()));
        }
        Some(key)
    }

    /// Keeps `icon`, the favicon `page` showed, as its origin's seen icon, so it
    /// is delivered on later runs. Returns the origin key, or `None` for pages
    /// that have no site icon. The caller skips icons it already kept.
    pub fn remember(&self, page: &str, icon: Arc<[u8]>) -> Option<String> {
        let key = origin_key(page)?;
        self.send(Task::Remember {
            key: key.clone(),
            icon,
        });
        Some(key)
    }

    fn send(&self, task: Task) {
        if self.lookups.send(task).is_err() {
            tracing::warn!("favicon cache thread is gone");
        }
    }
}

/// Reads one origin from the cache and delivers its icon if it has one. Returns
/// the job to fetch when the entry is missing or stale.
fn lookup(cache: &DiskCache, mut job: Job, now: u64, deliver: &Deliver) -> Option<Job> {
    if let Some(seen) = cache.load_seen(&job.key) {
        deliver(job.key.clone(), Arrived::Seen(seen));
    }
    let entry = cache.load(&job.key);
    if let Some(icon) = entry.as_ref().and_then(|e| e.icon.clone()) {
        deliver(job.key.clone(), Arrived::Site(icon));
    }
    let fetch = entry.as_ref().is_none_or(|e| is_stale(&e.meta, now));
    job.old = entry;
    fetch.then_some(job)
}

fn fetch_loop(cache: &DiskCache, queue: &FetchQueue<Job>, tiles: &Tiles, deliver: &Deliver) {
    let fetcher = match Fetcher::new() {
        Ok(f) => f,
        Err(error) => {
            tracing::warn!(%error, "site icons will not be fetched");
            return;
        }
    };
    loop {
        let Some(job) = queue.pop() else { return };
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
            deliver(job.key, Arrived::Site(icon));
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
    fn a_seen_icon_is_delivered_even_when_the_site_has_none() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = DiskCache::new(dir.path());
        cache.store_seen("k", b"page")?;
        cache.store("k", &next_entry(None, Outcome::Missing, 100).unwrap())?;
        let got = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&got);
        let deliver: Deliver = Arc::new(move |_, arrived| log.lock().unwrap().push(arrived));
        assert!(lookup(&cache, job("k"), 200, &deliver).is_none());
        assert_eq!(
            *got.lock().unwrap(),
            [Arrived::Seen(Arc::from(&b"page"[..]))]
        );
        Ok(())
    }

    #[test]
    fn remembered_icons_are_written_before_later_lookups() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let (deliver, _) = recorder();
        let tiles = Tiles {
            light: [240, 237, 229],
            dark: [32, 31, 28],
        };
        let service = IconService::start(dir.path(), tiles, deliver);
        let key = service.remember("https://a.test/x", Arc::from(&b"page"[..]));
        assert_eq!(key.as_deref(), Some("https_a.test"));
        assert_eq!(service.remember("about:blank", Arc::from(&b"x"[..])), None);
        let cache = DiskCache::new(dir.path());
        for _ in 0..200 {
            if cache.load_seen("https_a.test").is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            cache.load_seen("https_a.test").as_deref(),
            Some(&b"page"[..])
        );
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
