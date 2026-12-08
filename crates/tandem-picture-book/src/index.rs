//! The index of the picture book: one picture per profile and address, what
//! it may stand in for, and which goes when.
//!
//! Plain data, no I/O. Times are whole seconds since the Unix epoch, since the
//! index outlives the process. Each picture gets a new file number when it is
//! kept, never a reused one, so a picture being read on another thread is never
//! overwritten under it. The methods that drop pictures return the file numbers
//! to delete.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use url::Url;

/// The most bytes of pictures kept, in all profiles. The least recently used go
/// first. At about 100 KB a picture, this is some 2,000 pages.
pub const MAX_BYTES: u64 = 200 * 1024 * 1024;

/// How long a picture may stand in for its page, in seconds: a week. A page
/// older than that has likely changed enough that the swap would jump.
pub const MAX_AGE: u64 = 7 * 24 * 60 * 60;

/// A page loaded again within this many seconds of its picture is not captured
/// again, so a reload or a quick return does not pay for a second capture.
pub const FRESH_FOR: u64 = 60;

/// How far the page view's width may differ from the picture's, in points,
/// before the page would lay out differently.
const WIDTH_SLACK: f64 = 2.0;

/// The index format. A file with another version starts a fresh book.
pub const VERSION: u32 = 1;

/// The page view a picture was taken in, or one it would show in: its size in
/// points and its appearance.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Fit {
    /// The page view's width.
    pub width: f64,
    /// The page view's height.
    pub height: f64,
    /// The page view was in dark mode.
    pub dark: bool,
}

impl Fit {
    /// True when a picture taken in `self` can stand in for the page in a view
    /// `place`: the same width and appearance, and at least as tall. A taller
    /// picture is cut at the bottom, as the page would be.
    #[must_use]
    pub fn fits(self, place: Fit) -> bool {
        self.dark == place.dark
            && (self.width - place.width).abs() <= WIDTH_SLACK
            && self.height + WIDTH_SLACK >= place.height
    }
}

/// A kept picture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Its file number in the store.
    pub file: u64,
    /// The file's size.
    pub bytes: u64,
    /// The view it was taken in.
    pub fit: Fit,
    /// The site the page was on, for a sign-out there.
    pub site: Option<String>,
    /// When it was taken.
    pub taken: u64,
    /// When it was last taken or shown.
    pub used: u64,
}

/// What [`Index::keep`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// The file number to write the picture to.
    pub file: u64,
    /// Files to delete: the address's older picture and any pushed out.
    pub gone: Vec<u64>,
}

/// The picture book's index. Keys are a profile's name and a page's address,
/// see [`key_of`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Index {
    version: u32,
    /// The next file number.
    next: u64,
    entries: HashMap<String, Entry>,
    /// Bytes allowed, not saved: the app sets it.
    #[serde(skip, default = "max_bytes")]
    cap: u64,
}

fn max_bytes() -> u64 {
    MAX_BYTES
}

impl Default for Index {
    fn default() -> Self {
        Self {
            version: VERSION,
            next: 1,
            entries: HashMap::new(),
            cap: MAX_BYTES,
        }
    }
}

impl Index {
    /// An empty index that keeps at most `cap` bytes.
    #[must_use]
    pub fn with_cap(cap: u64) -> Self {
        Self {
            cap,
            ..Self::default()
        }
    }

    /// Reads an index from JSON. Refuses one of another version.
    ///
    /// # Errors
    /// The bytes are not an index of this version.
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        let index: Self = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if index.version != VERSION {
            return Err(format!("index version {}", index.version));
        }
        Ok(index)
    }

    /// The index as JSON.
    ///
    /// # Errors
    /// Never in practice: every field writes as JSON.
    pub fn to_json(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }

    /// True when the page at `key` is worth capturing at `now`: it has no
    /// picture taken in the last [`FRESH_FOR`] seconds.
    #[must_use]
    pub fn wants(&self, key: &str, now: u64) -> bool {
        self.entries
            .get(key)
            .is_none_or(|e| now.saturating_sub(e.taken) >= FRESH_FOR)
    }

    /// Keeps a picture of `bytes` for `key`, taken at `now` in `fit`, on `site`.
    /// Pushes out the least recently used pictures past the cap, never this one.
    pub fn keep(
        &mut self,
        key: &str,
        bytes: u64,
        fit: Fit,
        site: Option<String>,
        now: u64,
    ) -> Kept {
        let file = self.next;
        self.next += 1;
        let mut gone = Vec::new();
        let old = self.entries.insert(
            key.to_owned(),
            Entry {
                file,
                bytes,
                fit,
                site,
                taken: now,
                used: now,
            },
        );
        if let Some(old) = old {
            gone.push(old.file);
        }
        gone.extend(self.evict(key));
        Kept { file, gone }
    }

    /// Drops the least recently used pictures, other than `keep`, until the
    /// book fits its cap. Returns their files.
    fn evict(&mut self, keep: &str) -> Vec<u64> {
        let mut total = self.bytes();
        if total <= self.cap {
            return Vec::new();
        }
        let mut order: Vec<(u64, u64, String)> = self
            .entries
            .iter()
            .filter(|(k, _)| k.as_str() != keep)
            .map(|(k, e)| (e.used, e.file, k.clone()))
            .collect();
        order.sort_unstable();
        let mut gone = Vec::new();
        for (_, _, key) in order {
            if total <= self.cap {
                break;
            }
            if let Some(entry) = self.entries.remove(&key) {
                total -= entry.bytes;
                gone.push(entry.file);
            }
        }
        gone
    }

    /// The picture that may stand in for `key` in a view `place` at `now`: one
    /// young enough, taken in a view it fits.
    #[must_use]
    pub fn find(&self, key: &str, place: Fit, now: u64) -> Option<&Entry> {
        let entry = self.entries.get(key)?;
        (now.saturating_sub(entry.taken) < MAX_AGE && entry.fit.fits(place)).then_some(entry)
    }

    /// The picture of `key`, whatever its age and view.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Entry> {
        self.entries.get(key)
    }

    /// The picture of `key` was shown at `now`, so it goes later.
    pub fn touch(&mut self, key: &str, now: u64) {
        if let Some(entry) = self.entries.get_mut(key) {
            entry.used = entry.used.max(now);
        }
    }

    /// Drops every picture of `site`, at a sign-out there. Returns their files.
    pub fn forget_site(&mut self, site: &str) -> Vec<u64> {
        self.drop_where(|e| e.site.as_deref() == Some(site))
    }

    /// Drops every picture of a profile, given as it is in [`key_of`]. Returns
    /// their files.
    pub fn forget_profile(&mut self, profile: &str) -> Vec<u64> {
        let prefix = format!("{profile}{SEPARATOR}");
        let gone: Vec<String> = self
            .entries
            .keys()
            .filter(|k| k.starts_with(&prefix))
            .cloned()
            .collect();
        gone.iter()
            .filter_map(|k| self.entries.remove(k))
            .map(|e| e.file)
            .collect()
    }

    /// Drops the picture of `key`, if there is one. Returns its file.
    pub fn forget(&mut self, key: &str) -> Option<u64> {
        self.entries.remove(key).map(|e| e.file)
    }

    /// Drops every picture: history was cleared. Returns their files.
    pub fn forget_all(&mut self) -> Vec<u64> {
        self.entries.drain().map(|(_, e)| e.file).collect()
    }

    /// Drops pictures older than [`MAX_AGE`] at `now`. Returns their files.
    pub fn expire(&mut self, now: u64) -> Vec<u64> {
        self.drop_where(|e| now.saturating_sub(e.taken) >= MAX_AGE)
    }

    fn drop_where(&mut self, gone: impl Fn(&Entry) -> bool) -> Vec<u64> {
        let mut files = Vec::new();
        self.entries.retain(|_, e| {
            let drop = gone(e);
            if drop {
                files.push(e.file);
            }
            !drop
        });
        files
    }

    /// Every file the index names.
    pub fn files(&self) -> impl Iterator<Item = u64> + '_ {
        self.entries.values().map(|e| e.file)
    }

    /// How many pictures are kept.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when no picture is kept.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The bytes the kept pictures take on disk.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.entries.values().map(|e| e.bytes).sum()
    }
}

/// Between a key's profile and address. Neither holds it.
const SEPARATOR: char = ' ';

/// The key a page's picture is kept under in `profile`: its URL without the
/// fragment, since a fragment only scrolls. `None` for anything but a web page.
/// `profile` names the profile, empty for Default.
#[must_use]
pub fn key_of(profile: &str, url: &str) -> Option<String> {
    let mut url = Url::parse(url).ok()?;
    if !matches!(url.scheme(), "https" | "http") {
        return None;
    }
    url.set_fragment(None);
    Some(format!("{profile}{SEPARATOR}{url}"))
}

/// The key a tab's last frame is kept under in `profile`, wherever its page was
/// scrolled, so the tab can come back to it after it unloads. Only that tab
/// shows it. `tab` is the tab's ID as text. See `TANDEM_ONE_LIVE_PAGE`.
#[must_use]
pub fn tab_key_of(profile: &str, tab: &str) -> String {
    format!("{profile}{SEPARATOR}tab:{tab}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: Fit = Fit {
        width: 1280.0,
        height: 820.0,
        dark: false,
    };

    fn key(url: &str) -> String {
        key_of("", url).unwrap()
    }

    #[test]
    fn keys_drop_the_fragment_and_refuse_other_schemes() {
        assert_eq!(key("https://a.com/x#top"), key("https://a.com/x"));
        assert_ne!(key_of("p", "https://a.com/"), key_of("", "https://a.com/"));
        assert_eq!(key_of("", "about:blank"), None);
        assert_eq!(key_of("", "file:///etc/hosts"), None);
        assert_eq!(key_of("", "not a url"), None);
    }

    #[test]
    fn a_kept_picture_is_found_in_a_view_it_fits() {
        let mut index = Index::default();
        let k = key("https://a.com/");
        let kept = index.keep(&k, 100, VIEW, Some("a.com".into()), 10);
        assert!(kept.gone.is_empty());
        assert_eq!(index.find(&k, VIEW, 20).map(|e| e.file), Some(kept.file));
        let narrower = Fit {
            width: 1000.0,
            ..VIEW
        };
        assert!(index.find(&k, narrower, 20).is_none());
        let dark = Fit { dark: true, ..VIEW };
        assert!(index.find(&k, dark, 20).is_none());
        let shorter = Fit {
            height: 700.0,
            ..VIEW
        };
        assert!(index.find(&k, shorter, 20).is_some());
        let taller = Fit {
            height: 900.0,
            ..VIEW
        };
        assert!(index.find(&k, taller, 20).is_none());
    }

    #[test]
    fn an_old_picture_shows_no_more() {
        let mut index = Index::default();
        let k = key("https://a.com/");
        index.keep(&k, 100, VIEW, None, 10);
        assert!(index.find(&k, VIEW, 10 + MAX_AGE - 1).is_some());
        assert!(index.find(&k, VIEW, 10 + MAX_AGE).is_none());
        assert_eq!(index.expire(10 + MAX_AGE).len(), 1);
        assert!(index.is_empty());
    }

    #[test]
    fn a_fresh_picture_is_not_taken_again() {
        let mut index = Index::default();
        let k = key("https://a.com/");
        assert!(index.wants(&k, 0));
        index.keep(&k, 100, VIEW, None, 100);
        assert!(!index.wants(&k, 100 + FRESH_FOR - 1));
        assert!(index.wants(&k, 100 + FRESH_FOR));
    }

    #[test]
    fn keeping_again_gives_a_new_file_and_drops_the_old() {
        let mut index = Index::default();
        let k = key("https://a.com/");
        let first = index.keep(&k, 100, VIEW, None, 1);
        let second = index.keep(&k, 120, VIEW, None, 2);
        assert_ne!(first.file, second.file);
        assert_eq!(second.gone, vec![first.file]);
        assert_eq!(index.bytes(), 120);
    }

    #[test]
    fn the_least_recently_used_go_first_past_the_cap() {
        let mut index = Index::with_cap(300);
        let (a, b, c, d) = (
            key("https://a.com/"),
            key("https://b.com/"),
            key("https://c.com/"),
            key("https://d.com/"),
        );
        let fa = index.keep(&a, 100, VIEW, None, 1).file;
        let fb = index.keep(&b, 100, VIEW, None, 2).file;
        index.keep(&c, 100, VIEW, None, 3);
        // a was shown again, so b is now the least recently used.
        index.touch(&a, 4);
        let kept = index.keep(&d, 100, VIEW, None, 5);
        assert_eq!(kept.gone, vec![fb]);
        assert!(index.get(&a).is_some_and(|e| e.file == fa));
        assert!(index.get(&b).is_none());
        assert_eq!(index.bytes(), 300);
    }

    #[test]
    fn a_picture_bigger_than_the_cap_pushes_out_the_rest_but_stays() {
        let mut index = Index::with_cap(150);
        let a = key("https://a.com/");
        let b = key("https://b.com/");
        let fa = index.keep(&a, 100, VIEW, None, 1).file;
        let kept = index.keep(&b, 200, VIEW, None, 2);
        assert_eq!(kept.gone, vec![fa]);
        assert!(index.get(&b).is_some());
    }

    #[test]
    fn a_sign_out_drops_its_site_only() {
        let mut index = Index::default();
        index.keep(
            &key("https://mail.a.com/"),
            1,
            VIEW,
            Some("a.com".into()),
            1,
        );
        index.keep(&key("https://b.com/"), 1, VIEW, Some("b.com".into()), 1);
        assert_eq!(index.forget_site("a.com").len(), 1);
        assert_eq!(index.len(), 1);
    }

    #[test]
    fn clearing_history_drops_everything() {
        let mut index = Index::default();
        index.keep(&key("https://a.com/"), 1, VIEW, None, 1);
        index.keep(&key("https://b.com/"), 1, VIEW, None, 1);
        assert_eq!(index.forget_all().len(), 2);
        assert!(index.is_empty());
    }

    #[test]
    fn the_index_reads_back_and_refuses_another_version() {
        let mut index = Index::default();
        index.keep(&key("https://a.com/"), 7, VIEW, Some("a.com".into()), 3);
        let json = index.to_json().unwrap();
        let back = Index::from_json(&json).unwrap();
        assert_eq!(back, index);
        let other = String::from_utf8(json)
            .unwrap()
            .replace(&format!("\"version\":{VERSION}"), "\"version\":999");
        assert!(Index::from_json(other.as_bytes()).is_err());
    }

    #[test]
    fn a_tab_keeps_its_own_picture_beside_its_address() {
        let mut index = Index::default();
        let tab = tab_key_of("", "6c1f");
        let page = key("https://example.com/");
        assert_ne!(tab, page);
        assert!(
            key_of("", "tab:6c1f").is_none(),
            "no address makes a tab key"
        );
        index.keep(&page, 10, VIEW, Some("example.com".into()), 0);
        let kept = index.keep(&tab, 10, VIEW, Some("example.com".into()), 0);
        assert!(index.find(&tab, VIEW, 1).is_some());
        assert_eq!(index.forget(&tab), Some(kept.file));
        assert_eq!(index.forget(&tab), None);
        assert!(index.find(&page, VIEW, 1).is_some());
    }

    #[test]
    fn a_tabs_picture_goes_with_its_site_and_profile() {
        let mut index = Index::default();
        let tab = tab_key_of("work", "6c1f");
        index.keep(&tab, 10, VIEW, Some("example.com".into()), 0);
        assert_eq!(index.forget_site("example.com").len(), 1);
        index.keep(&tab, 10, VIEW, Some("example.com".into()), 0);
        assert_eq!(index.forget_profile("work").len(), 1);
    }
}
