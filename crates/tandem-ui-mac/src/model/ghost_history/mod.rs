//! Ghost history: a picture of every entry in a tab's history, so back and
//! forward show the page within a frame at any depth while it loads again
//! underneath. Plain data. Behind `TANDEM_GHOST_HISTORY`.
//!
//! Chromium keeps only the last few pages a tab left alive, in its back/forward
//! cache ([`cached`]). A step to one of those is already instant, so it gets no
//! picture. A deeper step loads the page again from the HTTP cache, which takes
//! 25 to 140 ms, and the picture covers that wait.
//!
//! A page left at its top shows its picture from the picture book, kept on disk
//! by address. A page left scrolled comes back where it was, so the book's
//! picture of its top would jump. [`GhostHistory`] keeps those pictures, in
//! memory, by entry: its place in the tab's history and its address. They
//! follow the picture book's rules: never in a private window, never from a
//! page an agent drives, a `no-store` page or a page with a secret field in
//! use, gone at a sign-out on its site, when history is cleared, under memory
//! pressure and [`MAX_AGE`] after they were taken. A picture shows only in a
//! page view of the same width and appearance.

pub mod cached;
pub mod swipe;

use std::collections::HashMap;
use std::hash::Hash;
use std::time::{Duration, Instant};

use url::Url;

use super::last_frame::{is_sign_out, site_of};

/// The most pictures kept for one tab.
pub const MAX_PER_TAB: usize = 12;

/// The most pictures kept in all. At about 100 KB each, near 2.4 MB.
pub const MAX_PICTURES: usize = 24;

/// How far the page view's width may differ from the picture's, in points,
/// before the page would lay out differently.
const WIDTH_SLACK: f64 = 2.0;

/// A picture as taken.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    /// The picture, as a JPEG.
    pub jpeg: Vec<u8>,
    /// The page view's width when it was taken, in points.
    pub width: f64,
    /// The page view's height when it was taken.
    pub height: f64,
    /// The page view was in dark mode.
    pub dark: bool,
}

/// Where a picture would show: the page view's size in points, and its
/// appearance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// The page view's width.
    pub width: f64,
    /// The page view's height.
    pub height: f64,
    /// The page view is in dark mode.
    pub dark: bool,
}

impl Seen {
    /// True when the picture can stand in for the page at `place`: taken in a
    /// view of the same width and appearance, and at least as tall.
    #[must_use]
    pub fn fits(&self, place: Place) -> bool {
        self.dark == place.dark
            && (self.width - place.width).abs() <= WIDTH_SLACK
            && self.height + WIDTH_SLACK >= place.height
    }
}

/// The address a picture is kept under: a web page's URL without its
/// fragment, since a fragment only scrolls. `None` for anything else.
#[must_use]
pub fn key_of(url: &str) -> Option<String> {
    let mut url = Url::parse(url).ok()?;
    if !matches!(url.scheme(), "https" | "http") {
        return None;
    }
    url.set_fragment(None);
    Some(url.into())
}

/// How long a picture is kept after it was taken, as for last frames.
pub const MAX_AGE: Duration = super::last_frame::MAX_AGE;

/// An entry in a tab's history: its place, counted from the oldest, and its
/// address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The entry's place in the tab's history, 0 for the oldest.
    pub index: usize,
    /// The entry's address.
    pub url: String,
}

impl Entry {
    /// An entry at `index` showing `url`.
    #[must_use]
    pub fn new(index: usize, url: &str) -> Self {
        Self {
            index,
            url: url.to_owned(),
        }
    }

    /// True when `other` is the same entry: the same place and the same page.
    /// A fragment only scrolls, so it does not count.
    #[must_use]
    pub fn same(&self, other: &Entry) -> bool {
        self.index == other.index
            && key_of(&self.url).is_some_and(|k| key_of(&other.url) == Some(k))
    }
}

/// A kept picture.
#[derive(Debug)]
struct Ghost {
    entry: Entry,
    seen: Seen,
    /// The site the page was on, for a sign-out there.
    site: Option<String>,
    /// When it was taken.
    at: Instant,
}

/// Every tab's pictures, by tab `T`.
#[derive(Debug)]
pub struct GhostHistory<T> {
    tabs: HashMap<T, Vec<Ghost>>,
}

impl<T> Default for GhostHistory<T> {
    fn default() -> Self {
        Self {
            tabs: HashMap::new(),
        }
    }
}

impl<T: Eq + Hash + Clone> GhostHistory<T> {
    /// Keeps `seen` as the picture of `entry` in `tab`, taken at `now`, in place
    /// of any older one of that entry. Drops the oldest past the caps.
    pub fn keep(&mut self, tab: &T, entry: Entry, seen: Seen, now: Instant) {
        if key_of(&entry.url).is_none() {
            return;
        }
        let site = site_of(&entry.url);
        let ghosts = self.tabs.entry(tab.clone()).or_default();
        ghosts.retain(|g| g.entry.index != entry.index);
        ghosts.push(Ghost {
            entry,
            seen,
            site,
            at: now,
        });
        if ghosts.len() > MAX_PER_TAB {
            drop_oldest(ghosts);
        }
        while self.len() > MAX_PICTURES {
            let oldest = self
                .tabs
                .iter()
                .filter_map(|(tab, ghosts)| Some((tab, ghosts.iter().map(|g| g.at).min()?)))
                .min_by_key(|(_, at)| *at)
                .map(|(tab, _)| tab.clone());
            let Some(oldest) = oldest else { break };
            if let Some(ghosts) = self.tabs.get_mut(&oldest) {
                drop_oldest(ghosts);
            }
        }
    }

    /// The tab's history holds `len` entries now. Entries past them were cut
    /// by a new page, so their pictures go.
    pub fn branched(&mut self, tab: &T, len: usize) {
        if let Some(ghosts) = self.tabs.get_mut(tab) {
            ghosts.retain(|g| g.entry.index < len);
        }
    }

    /// Drops the picture of `entry` in `tab`: it was left at its top, so the
    /// picture book's picture stands for it.
    pub fn forget(&mut self, tab: &T, entry: &Entry) {
        if let Some(ghosts) = self.tabs.get_mut(tab) {
            ghosts.retain(|g| !g.entry.same(entry));
        }
    }

    /// The picture to show while the tab steps to `entry` at `place`, if one is
    /// young enough and fits. It stays kept for the next step.
    #[must_use]
    pub fn find(&self, tab: &T, entry: &Entry, place: Place, now: Instant) -> Option<&Seen> {
        let ghost = self.tabs.get(tab)?.iter().find(|g| g.entry.same(entry))?;
        (now.saturating_duration_since(ghost.at) < MAX_AGE && ghost.seen.fits(place))
            .then_some(&ghost.seen)
    }

    /// Drops a closed tab's pictures, or those of a tab moving to another
    /// profile.
    pub fn forget_tab(&mut self, tab: &T) {
        self.tabs.remove(tab);
    }

    /// Drops every picture: history was cleared, or memory runs short.
    pub fn forget_all(&mut self) {
        self.tabs.clear();
    }

    /// A page went to `url`. If that signs out, drops every picture of its
    /// site. Returns how many went.
    pub fn navigated(&mut self, url: &str) -> usize {
        if !is_sign_out(url) {
            return 0;
        }
        let Some(site) = site_of(url) else { return 0 };
        self.retain(|g| g.site.as_deref() != Some(site.as_str()))
    }

    /// Drops pictures older than [`MAX_AGE`]. Returns how many went.
    pub fn expire(&mut self, now: Instant) -> usize {
        self.retain(|g| now.saturating_duration_since(g.at) < MAX_AGE)
    }

    /// How many pictures are kept.
    #[must_use]
    pub fn len(&self) -> usize {
        self.tabs.values().map(Vec::len).sum()
    }

    /// True when no picture is kept.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The bytes the kept pictures hold.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.tabs
            .values()
            .flatten()
            .map(|g| g.seen.jpeg.len())
            .sum()
    }

    /// Keeps the pictures `keep` says yes to. Returns how many went.
    fn retain(&mut self, keep: impl Fn(&Ghost) -> bool) -> usize {
        let before = self.len();
        for ghosts in self.tabs.values_mut() {
            ghosts.retain(&keep);
        }
        self.tabs.retain(|_, ghosts| !ghosts.is_empty());
        before - self.len()
    }
}

/// Drops the oldest picture in `ghosts`.
fn drop_oldest(ghosts: &mut Vec<Ghost>) {
    if let Some(i) = ghosts
        .iter()
        .enumerate()
        .min_by_key(|(_, g)| g.at)
        .map(|(i, _)| i)
    {
        ghosts.remove(i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: Place = Place {
        width: 1280.0,
        height: 800.0,
        dark: false,
    };

    fn seen(byte: u8) -> Seen {
        Seen {
            jpeg: vec![byte],
            width: 1280.0,
            height: 800.0,
            dark: false,
        }
    }

    fn entry(index: usize, url: &str) -> Entry {
        Entry::new(index, url)
    }

    #[test]
    fn a_picture_shows_for_its_own_entry_only() {
        let now = Instant::now();
        let mut ghosts = GhostHistory::<u8>::default();
        ghosts.keep(&1, entry(2, "https://a.example/news"), seen(1), now);
        let found = |g: &GhostHistory<u8>, tab, e: Entry| g.find(&tab, &e, PLACE, now).is_some();
        assert!(found(&ghosts, 1, entry(2, "https://a.example/news")));
        assert!(found(&ghosts, 1, entry(2, "https://a.example/news#top")));
        assert!(!found(&ghosts, 1, entry(3, "https://a.example/news")));
        assert!(!found(&ghosts, 1, entry(2, "https://a.example/news?p=2")));
        assert!(!found(&ghosts, 2, entry(2, "https://a.example/news")));
    }

    #[test]
    fn a_new_picture_of_an_entry_takes_the_old_ones_place() {
        let now = Instant::now();
        let mut ghosts = GhostHistory::<u8>::default();
        ghosts.keep(&1, entry(0, "https://a.example/"), seen(1), now);
        ghosts.keep(&1, entry(0, "https://a.example/"), seen(2), now);
        assert_eq!(ghosts.len(), 1);
        let shown = ghosts.find(&1, &entry(0, "https://a.example/"), PLACE, now);
        assert_eq!(shown.map(|s| s.jpeg.clone()), Some(vec![2]));
    }

    #[test]
    fn only_web_pages_are_kept() {
        let now = Instant::now();
        let mut ghosts = GhostHistory::<u8>::default();
        ghosts.keep(&1, entry(0, "about:blank"), seen(1), now);
        ghosts.keep(&1, entry(1, "tandem://start"), seen(1), now);
        assert!(ghosts.is_empty());
    }

    #[test]
    fn a_new_page_cuts_the_entries_after_it() {
        let now = Instant::now();
        let mut ghosts = GhostHistory::<u8>::default();
        for i in 0..4 {
            ghosts.keep(
                &1,
                entry(i, &format!("https://a.example/{i}")),
                seen(1),
                now,
            );
        }
        ghosts.branched(&1, 2);
        assert_eq!(ghosts.len(), 2);
        ghosts.forget(&1, &entry(0, "https://a.example/0#x"));
        assert_eq!(ghosts.len(), 1);
        assert!(
            ghosts
                .find(&1, &entry(1, "https://a.example/1"), PLACE, now)
                .is_some()
        );
        assert!(
            ghosts
                .find(&1, &entry(2, "https://a.example/2"), PLACE, now)
                .is_none()
        );
    }

    #[test]
    fn the_oldest_go_past_the_caps() {
        let start = Instant::now();
        let mut ghosts = GhostHistory::<u8>::default();
        for i in 0..MAX_PER_TAB + 2 {
            let at = start + Duration::from_secs(i as u64);
            ghosts.keep(&1, entry(i, &format!("https://a.example/{i}")), seen(1), at);
        }
        assert_eq!(ghosts.len(), MAX_PER_TAB);
        let now = start + Duration::from_secs(60);
        assert!(
            ghosts
                .find(&1, &entry(0, "https://a.example/0"), PLACE, now)
                .is_none()
        );
        assert!(
            ghosts
                .find(&1, &entry(2, "https://a.example/2"), PLACE, now)
                .is_some()
        );
        for tab in 2..6u8 {
            for i in 0..MAX_PER_TAB {
                let at = start + Duration::from_secs(100 * u64::from(tab) + i as u64);
                ghosts.keep(
                    &tab,
                    entry(i, &format!("https://b.example/{i}")),
                    seen(1),
                    at,
                );
            }
        }
        assert_eq!(ghosts.len(), MAX_PICTURES);
        assert!(
            ghosts
                .find(&1, &entry(5, "https://a.example/5"), PLACE, now)
                .is_none()
        );
    }

    #[test]
    fn pictures_go_at_a_sign_out_with_age_and_with_their_tab() {
        let now = Instant::now();
        let mut ghosts = GhostHistory::<u8>::default();
        ghosts.keep(&1, entry(0, "https://mail.example.com/inbox"), seen(1), now);
        ghosts.keep(&1, entry(1, "https://news.example.org/"), seen(1), now);
        ghosts.keep(&2, entry(0, "https://news.example.org/"), seen(1), now);
        assert_eq!(ghosts.navigated("https://accounts.example.com/logout"), 1);
        assert_eq!(ghosts.len(), 2);
        ghosts.forget_tab(&2);
        assert_eq!(ghosts.len(), 1);
        assert_eq!(ghosts.expire(now + MAX_AGE), 1);
        assert!(ghosts.is_empty());
    }

    #[test]
    fn a_picture_shows_only_where_it_fits() {
        let now = Instant::now();
        let mut ghosts = GhostHistory::<u8>::default();
        ghosts.keep(&1, entry(0, "https://a.example/"), seen(1), now);
        let dark = Place {
            dark: true,
            ..PLACE
        };
        let narrow = Place {
            width: 900.0,
            ..PLACE
        };
        assert!(
            ghosts
                .find(&1, &entry(0, "https://a.example/"), dark, now)
                .is_none()
        );
        assert!(
            ghosts
                .find(&1, &entry(0, "https://a.example/"), narrow, now)
                .is_none()
        );
    }
}
