//! What the predictors know about the human's habits: each page's visits, the
//! time of day of those visits, and which page they opened after which.
//!
//! Built one visit at a time, so a replay learns only from the past.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tandem_history::frecency::recency_weight;

use super::address;

/// Visits further apart than this are not one browsing run, so the second is not
/// counted as what the human opened after the first.
pub const SESSION_GAP: Duration = Duration::from_secs(30 * 60);

/// Parts the day is split into for time of day: four hours each.
pub const DAY_PARTS: usize = 6;

/// A page, as the predictors see it.
#[derive(Debug, Clone)]
pub struct Page {
    /// Its URL, shared with the lookup by URL.
    pub url: Arc<str>,
    /// Visits by the human.
    pub visits: u32,
    /// The last visit.
    pub last: SystemTime,
    /// Visits in each part of the day.
    pub day_parts: [u16; DAY_PARTS],
}

impl Page {
    /// Frecency, as the command bar ranks pages: visits weighed by how recent.
    #[must_use]
    pub fn frecency(&self, now: SystemTime) -> f64 {
        let age = now.duration_since(self.last).unwrap_or_default();
        f64::from(self.visits) * recency_weight(age)
    }

    /// How much more often than average the human visits it in `part` of the
    /// day: 1 is average. Smoothed, so a page seen once does not swing far.
    #[must_use]
    pub fn day_part_lift(&self, part: usize) -> f64 {
        let here = f64::from(self.day_parts.get(part).copied().unwrap_or(0));
        let parts = DAY_PARTS as f64;
        (here + 1.0) / (f64::from(self.visits) + parts) * parts
    }
}

/// The part of the day `at` falls in. Hours are UTC: what matters is that every
/// visit and every prediction use the same clock.
#[must_use]
pub fn day_part(at: SystemTime) -> usize {
    let secs = at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let hour = (secs / 3600) % 24;
    usize::try_from(hour).unwrap_or(0) * DAY_PARTS / 24
}

/// Pages and the moves between them.
#[derive(Debug, Default)]
pub struct Learned {
    ids: HashMap<Arc<str>, u32>,
    pages: Vec<Page>,
    /// Pages by their address as typed, see [`address`], for prefix lookups.
    by_address: BTreeSet<(String, u32)>,
    /// For each page, the pages opened right after it, with counts.
    next: HashMap<u32, Vec<(u32, u32)>>,
    last: Option<(u32, SystemTime)>,
}

impl Learned {
    /// Learns from `visits`, oldest first.
    #[must_use]
    pub fn from_visits<'a>(visits: impl IntoIterator<Item = (&'a str, SystemTime)>) -> Self {
        let mut learned = Self::default();
        for (url, at) in visits {
            learned.observe(url, at);
        }
        learned
    }

    /// Records one visit by the human. Visits come oldest first.
    pub fn observe(&mut self, url: &str, at: SystemTime) {
        let id = self.intern(url, at);
        if let Some(page) = usize::try_from(id).ok().and_then(|i| self.pages.get_mut(i)) {
            page.visits = page.visits.saturating_add(1);
            page.last = page.last.max(at);
            if let Some(n) = page.day_parts.get_mut(day_part(at)) {
                *n = n.saturating_add(1);
            }
        }
        if let Some((from, then)) = self.last
            && from != id
            && at.duration_since(then).unwrap_or_default() <= SESSION_GAP
        {
            let row = self.next.entry(from).or_default();
            match row.iter_mut().find(|(to, _)| *to == id) {
                Some((_, n)) => *n = n.saturating_add(1),
                None => row.push((id, 1)),
            }
        }
        self.last = Some((id, at));
    }

    fn intern(&mut self, url: &str, at: SystemTime) -> u32 {
        if let Some(&id) = self.ids.get(url) {
            return id;
        }
        let id = u32::try_from(self.pages.len()).unwrap_or(u32::MAX);
        let shared: Arc<str> = Arc::from(url);
        self.ids.insert(Arc::clone(&shared), id);
        self.by_address.insert((address(url), id));
        self.pages.push(Page {
            url: shared,
            visits: 0,
            last: at,
            day_parts: [0; DAY_PARTS],
        });
        id
    }

    /// When the last visit was made, if any.
    #[must_use]
    pub fn last_visit(&self) -> Option<SystemTime> {
        self.last.map(|(_, at)| at)
    }

    /// Every page seen, in the order first seen.
    #[must_use]
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }

    /// Pages whose address as typed starts with `prefix`, already in that form.
    pub fn starting_with<'a, 'p>(
        &'a self,
        prefix: &'p str,
    ) -> impl Iterator<Item = (u32, &'a Page)> + 'p
    where
        'a: 'p,
    {
        self.by_address
            .range((prefix.to_owned(), 0)..)
            .take_while(move |(a, _)| a.starts_with(prefix))
            .filter_map(|(_, id)| Some((*id, self.page(*id)?)))
    }

    /// The page with this id.
    #[must_use]
    pub fn page(&self, id: u32) -> Option<&Page> {
        self.pages.get(usize::try_from(id).ok()?)
    }

    /// The id of the page at `url`, if seen.
    #[must_use]
    pub fn id(&self, url: &str) -> Option<u32> {
        self.ids.get(url).copied()
    }

    /// Pages opened right after `url`, with how often, in the order first seen.
    #[must_use]
    pub fn next_after(&self, url: &str) -> &[(u32, u32)] {
        self.id(url)
            .and_then(|id| self.next.get(&id))
            .map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: Duration = Duration::from_secs(1_000_000_000);

    fn at(mins: u64) -> SystemTime {
        UNIX_EPOCH + T0 + Duration::from_secs(mins * 60)
    }

    #[test]
    fn counts_visits_and_moves() {
        let learned = Learned::from_visits([
            ("https://a.test/", at(0)),
            ("https://b.test/", at(1)),
            ("https://a.test/", at(2)),
            ("https://b.test/", at(3)),
            ("https://c.test/", at(4)),
        ]);
        let a = learned
            .id("https://a.test/")
            .and_then(|id| learned.page(id));
        assert_eq!(a.map(|p| p.visits), Some(2));
        let b = learned.id("https://b.test/");
        let after_a = learned.next_after("https://a.test/");
        assert_eq!(after_a, [(b.unwrap_or(9), 2)]);
        assert_eq!(learned.next_after("https://b.test/").len(), 2);
    }

    #[test]
    fn finds_pages_by_typed_prefix() {
        let learned = Learned::from_visits([
            ("https://www.mail.test/", at(0)),
            ("https://map.test/", at(1)),
            ("https://news.test/", at(2)),
        ]);
        let found: Vec<&str> = learned.starting_with("ma").map(|(_, p)| &*p.url).collect();
        assert_eq!(found, ["https://www.mail.test/", "https://map.test/"]);
        assert_eq!(learned.starting_with("x").count(), 0);
    }

    #[test]
    fn a_long_pause_breaks_the_run() {
        let learned =
            Learned::from_visits([("https://a.test/", at(0)), ("https://b.test/", at(45))]);
        assert!(learned.next_after("https://a.test/").is_empty());
    }

    #[test]
    fn a_reload_is_not_a_move() {
        let learned =
            Learned::from_visits([("https://a.test/", at(0)), ("https://a.test/", at(1))]);
        assert!(learned.next_after("https://a.test/").is_empty());
    }

    #[test]
    fn day_part_lift_favours_the_usual_time() {
        let learned = Learned::from_visits((0..5).map(|d| ("https://a.test/", at(d * 24 * 60))));
        let page = &learned.pages()[0];
        let usual = day_part(at(0));
        let other = (usual + 3) % DAY_PARTS;
        assert!(page.day_part_lift(usual) > 2.0);
        assert!(page.day_part_lift(other) < 0.6);
    }
}
