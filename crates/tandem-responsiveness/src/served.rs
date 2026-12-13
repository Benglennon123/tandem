//! How each page the human waited on was served, and how long they waited.
//!
//! A page reaches the screen one of nine ways, the [`Served`] sources. Which one
//! is known in three places, so [`Serving`] joins them per tab:
//!
//! - The chrome loads a page ahead in a hidden tab: the command bar's top match,
//!   or a sidebar row the pointer rests on. That page never reports its own load,
//!   since it started hidden, so it counts when its tab comes on screen.
//! - The shell covers a tab with its last frame or a picture while its page
//!   loads, and the engine says when a back or forward step came from the
//!   back/forward cache.
//! - The page's own load report says whether it was prerendered, prefetched,
//!   from the HTTP cache, over a warm connection or a cold one. See [`classify`].
//!
//! Plain data, no clock of its own: callers pass the instant. Only counts and
//! milliseconds come out, never a site.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::histogram::Histogram;
use crate::load::{LoadKind, PageLoad, Phase};

/// How a page the human waited on was served. The names match the instant
/// benchmark's where they mean the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Served {
    /// Loaded ahead in a hidden tab for the command bar's top match, then opened.
    AheadCommandbar,
    /// An unloaded sidebar tab loaded again while the pointer rested on its row.
    AheadHover,
    /// Prerendered on hover or press, then shown.
    Prerender,
    /// The document was prefetched by link ahead, then loaded.
    Prefetch,
    /// Restored from the back/forward cache.
    Bfcache,
    /// Covered by the tab's last frame or the page's picture while it loaded.
    Frame,
    /// The document came from the HTTP cache.
    HttpCache,
    /// Fetched over a connection that was open already, or opened ahead.
    Warm,
    /// Fetched over a new connection.
    Cold,
}

impl Served {
    /// Every source, in the order reports and telemetry list them.
    pub const ALL: [Served; 9] = [
        Served::AheadCommandbar,
        Served::AheadHover,
        Served::Prerender,
        Served::Prefetch,
        Served::Bfcache,
        Served::Frame,
        Served::HttpCache,
        Served::Warm,
        Served::Cold,
    ];

    /// The name in files, reports and telemetry.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Served::AheadCommandbar => "ahead_commandbar",
            Served::AheadHover => "ahead_hover",
            Served::Prerender => "prerender",
            Served::Prefetch => "prefetch",
            Served::Bfcache => "bfcache",
            Served::Frame => "frame",
            Served::HttpCache => "http_cache",
            Served::Warm => "warm",
            Served::Cold => "cold",
        }
    }
}

/// How a page that loaded on screen was served, from its own load report.
/// A prerendered page was shown on activation. Then a prefetched document, one
/// from the HTTP cache, one over a connection with no lookup or handshake, and
/// the rest cold. The order matches the instant benchmark's.
#[must_use]
pub fn classify(load: &PageLoad) -> Served {
    let phase = |p| load.phases.get(&p).copied().unwrap_or(0);
    if load.kind == LoadKind::Prerender {
        Served::Prerender
    } else if load.prefetched {
        Served::Prefetch
    } else if load.cached {
        Served::HttpCache
    } else if phase(Phase::Dns) == 0 && phase(Phase::Connect) == 0 {
        Served::Warm
    } else {
        Served::Cold
    }
}

/// The wait a page's own report gives: until its first paint, from the start or,
/// for a prerendered page, from when it was shown. None if it never painted.
#[must_use]
pub fn report_wait(load: &PageLoad) -> Option<Duration> {
    load.phases
        .get(&Phase::FirstPaint)
        .map(|&ms| Duration::from_millis(ms.into()))
}

/// Pages served, by source, and the wait on each where it means something.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServedTally {
    /// Pages by how they were served.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub counts: BTreeMap<Served, u64>,
    /// The human's wait on each, by source. A frame has none: the cover shows
    /// with the change.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub waits: BTreeMap<Served, Histogram>,
}

impl ServedTally {
    /// Counts one page served by `served`, with its wait if known.
    pub fn record(&mut self, served: Served, wait: Option<Duration>) {
        *self.counts.entry(served).or_default() += 1;
        if let Some(wait) = wait {
            self.waits.entry(served).or_default().record(wait);
        }
    }

    /// Adds `other` into this one.
    pub fn merge(&mut self, other: &ServedTally) {
        for (s, n) in &other.counts {
            *self.counts.entry(*s).or_default() += n;
        }
        for (s, h) in &other.waits {
            self.waits.entry(*s).or_default().merge(h);
        }
    }

    /// Whether nothing was served.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.counts.is_empty()
    }

    /// Pages served in all.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.counts.values().sum()
    }

    /// Pages served by `served`.
    #[must_use]
    pub fn count(&self, served: Served) -> u64 {
        self.counts.get(&served).copied().unwrap_or(0)
    }
}

/// One page served, as [`Serving`] tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    /// How it was served.
    pub served: Served,
    /// How long the human waited, if known.
    pub wait: Option<Duration>,
}

/// One tab's state.
#[derive(Debug, Clone, Copy, Default)]
struct TabState {
    /// A page loading ahead in it while hidden, and how.
    ahead: Option<Served>,
    /// The page loading ahead committed.
    committed: bool,
    /// Shown before the page loading ahead committed, at this instant.
    waiting: Option<Instant>,
    /// The page loaded ahead was counted. Its own report, if one comes, is not.
    counted: bool,
    /// A frame or picture covers the page coming.
    covered: bool,
}

/// Joins what the chrome, the shell and the page say about each tab into one
/// [`Hit`] per page the human waited on. Keyed by the caller's tab ID.
#[derive(Debug, Clone)]
pub struct Serving<K> {
    tabs: HashMap<K, TabState>,
}

impl<K> Default for Serving<K> {
    fn default() -> Self {
        Self {
            tabs: HashMap::new(),
        }
    }
}

impl<K: Copy + Eq + Hash> Serving<K> {
    /// A page started loading ahead in `tab`, hidden, served as `how`: one of
    /// the `Ahead` sources.
    pub fn ahead(&mut self, tab: K, how: Served) {
        self.tabs.insert(
            tab,
            TabState {
                ahead: Some(how),
                ..TabState::default()
            },
        );
    }

    /// A frame or picture now covers `tab` while its page loads.
    pub fn covered(&mut self, tab: K) {
        let state = self.tabs.entry(tab).or_default();
        if state.ahead.is_none() {
            state.covered = true;
        }
    }

    /// A navigation in `tab` replaced a covered one without a cover of its own.
    /// The page that comes counts by its own report.
    pub fn uncovered(&mut self, tab: K) {
        if let Some(state) = self.tabs.get_mut(&tab) {
            state.covered = false;
        }
    }

    /// `tab` came on screen at `at`. A page loaded ahead and committed counts now,
    /// at no wait. One not yet committed counts when it commits.
    pub fn shown(&mut self, tab: K, at: Instant) -> Option<Hit> {
        let state = self.tabs.get_mut(&tab)?;
        let how = state.ahead?;
        if state.waiting.is_some() {
            return None;
        }
        if state.committed {
            state.ahead = None;
            state.counted = true;
            return Some(Hit {
                served: how,
                wait: Some(Duration::ZERO),
            });
        }
        state.waiting = Some(at);
        None
    }

    /// `tab`'s main frame committed a document at `at`.
    pub fn committed(&mut self, tab: K, at: Instant) -> Option<Hit> {
        let state = self.tabs.get_mut(&tab)?;
        let Some(how) = state.ahead else {
            // A new document after one loaded ahead: its report counts again.
            state.counted = false;
            return None;
        };
        if let Some(since) = state.waiting {
            state.ahead = None;
            state.waiting = None;
            state.counted = true;
            return Some(Hit {
                served: how,
                wait: Some(at.saturating_duration_since(since)),
            });
        }
        state.committed = true;
        None
    }

    /// `tab` stopped loading. A page loaded ahead that the human opened and that
    /// never committed was stopped or replaced: it served nothing, and the next
    /// document counts by its own report.
    pub fn stopped(&mut self, tab: K) {
        if self
            .tabs
            .get(&tab)
            .is_some_and(|s| s.ahead.is_some() && s.waiting.is_some())
        {
            self.tabs.remove(&tab);
        }
    }

    /// A back or forward step in `tab` ended. A cached one counts now, with its
    /// wait until commit. A missed one counts from the page's own report.
    pub fn step(&mut self, tab: K, cached: bool, commit: Duration) -> Option<Hit> {
        if !cached {
            return None;
        }
        if let Some(state) = self.tabs.get_mut(&tab) {
            // The page is on show already. No report follows.
            state.covered = false;
        }
        Some(Hit {
            served: Served::Bfcache,
            wait: Some(commit),
        })
    }

    /// `tab`'s page reported its load. Counts it, unless it was loaded ahead and
    /// counted already. A covered page counts as a frame, unless it was
    /// prerendered and showed at once.
    pub fn report(&mut self, tab: K, load: &PageLoad) -> Option<Hit> {
        let state = self.tabs.remove(&tab).unwrap_or_default();
        if state.counted || state.ahead.is_some() {
            if state.ahead.is_some() {
                self.tabs.insert(tab, state);
            }
            return None;
        }
        let served = classify(load);
        if state.covered && served != Served::Prerender {
            return Some(Hit {
                served: Served::Frame,
                wait: None,
            });
        }
        Some(Hit {
            served,
            wait: report_wait(load),
        })
    }

    /// `tab`'s load failed: nothing was served.
    pub fn failed(&mut self, tab: K) {
        self.tabs.remove(&tab);
    }

    /// `tab` closed or gave its page back.
    pub fn closed(&mut self, tab: K) {
        self.tabs.remove(&tab);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn load(kind: LoadKind, dns: u32, connect: u32, first_paint: u32) -> PageLoad {
        let mut l = PageLoad {
            kind,
            ..PageLoad::default()
        };
        l.phases.insert(Phase::Dns, dns);
        l.phases.insert(Phase::Connect, connect);
        l.phases.insert(Phase::FirstPaint, first_paint);
        l
    }

    #[test]
    fn a_report_classifies_in_the_benchmarks_order() {
        let cold = load(LoadKind::Navigate, 20, 60, 900);
        assert_eq!(classify(&cold), Served::Cold);
        assert_eq!(classify(&load(LoadKind::Reload, 0, 0, 300)), Served::Warm);
        let mut l = cold.clone();
        l.phases.clear();
        assert_eq!(classify(&l), Served::Warm, "no lookup or handshake timed");
        let mut cached = cold.clone();
        cached.cached = true;
        assert_eq!(classify(&cached), Served::HttpCache);
        let mut prefetched = cached.clone();
        prefetched.prefetched = true;
        assert_eq!(classify(&prefetched), Served::Prefetch);
        let mut prerendered = prefetched.clone();
        prerendered.kind = LoadKind::Prerender;
        assert_eq!(classify(&prerendered), Served::Prerender);
        // A step the cache missed is served by the network like any load.
        assert_eq!(
            classify(&load(LoadKind::BackForward, 10, 30, 500)),
            Served::Cold
        );
    }

    #[test]
    fn a_page_loaded_ahead_and_committed_counts_at_no_wait_when_shown() {
        let t0 = Instant::now();
        let mut s = Serving::default();
        s.ahead(1, Served::AheadCommandbar);
        assert_eq!(s.committed(1, t0), None);
        let hit = s.shown(1, t0 + ms(500));
        assert_eq!(
            hit,
            Some(Hit {
                served: Served::AheadCommandbar,
                wait: Some(Duration::ZERO)
            })
        );
        assert_eq!(s.shown(1, t0 + ms(900)), None, "counted once");
    }

    #[test]
    fn a_page_shown_before_it_committed_counts_its_wait_at_commit() {
        let t0 = Instant::now();
        let mut s = Serving::default();
        s.ahead(7, Served::AheadHover);
        assert_eq!(s.shown(7, t0), None);
        assert_eq!(
            s.shown(7, t0 + ms(10)),
            None,
            "the first show starts the wait"
        );
        let hit = s.committed(7, t0 + ms(80));
        assert_eq!(
            hit,
            Some(Hit {
                served: Served::AheadHover,
                wait: Some(ms(80))
            })
        );
    }

    #[test]
    fn a_page_loaded_ahead_is_not_counted_again_by_its_report() {
        let t0 = Instant::now();
        let mut s = Serving::default();
        s.ahead(1, Served::AheadHover);
        // A report before it is shown: still loading ahead, not waited on.
        assert_eq!(s.report(1, &load(LoadKind::Navigate, 0, 0, 200)), None);
        s.committed(1, t0);
        assert!(s.shown(1, t0).is_some());
        assert_eq!(s.report(1, &load(LoadKind::Navigate, 0, 0, 200)), None);
        // The next document in the tab counts from its own report.
        s.committed(1, t0 + ms(5000));
        let hit = s.report(1, &load(LoadKind::Navigate, 10, 40, 700));
        assert_eq!(hit.map(|h| h.served), Some(Served::Cold));
        assert_eq!(hit.and_then(|h| h.wait), Some(ms(700)));
    }

    #[test]
    fn a_covered_page_counts_as_a_frame_unless_prerendered() {
        let mut s = Serving::default();
        s.covered(3);
        let hit = s.report(3, &load(LoadKind::BackForward, 10, 40, 700));
        assert_eq!(
            hit,
            Some(Hit {
                served: Served::Frame,
                wait: None
            })
        );
        // The cover is spent: the next page counts by its network.
        let hit = s.report(3, &load(LoadKind::Navigate, 0, 0, 120));
        assert_eq!(hit.map(|h| h.served), Some(Served::Warm));
        s.covered(3);
        let hit = s.report(3, &load(LoadKind::Prerender, 0, 0, 16));
        assert_eq!(hit.map(|h| h.served), Some(Served::Prerender));
    }

    #[test]
    fn a_replaced_cover_leaves_the_next_page_its_own_source() {
        let mut s = Serving::default();
        s.covered(3);
        s.uncovered(3);
        let hit = s.report(3, &load(LoadKind::Navigate, 10, 40, 700));
        assert_eq!(hit.map(|h| h.served), Some(Served::Cold));
        assert_eq!(hit.and_then(|h| h.wait), Some(ms(700)));
    }

    #[test]
    fn an_opened_page_stopped_before_commit_serves_nothing() {
        let t0 = Instant::now();
        let mut s = Serving::default();
        s.ahead(1, Served::AheadCommandbar);
        // Loading ahead and not yet opened: a stop keeps it.
        s.stopped(1);
        assert_eq!(s.shown(1, t0), None);
        s.stopped(1);
        // The next document is not the one loaded ahead.
        assert_eq!(s.committed(1, t0 + ms(3000)), None);
        let hit = s.report(1, &load(LoadKind::Navigate, 10, 40, 700));
        assert_eq!(hit.map(|h| h.served), Some(Served::Cold));
    }

    #[test]
    fn a_cached_step_counts_as_bfcache_and_spends_any_cover() {
        let mut s = Serving::default();
        s.covered(2);
        assert_eq!(s.step(2, false, ms(400)), None);
        let hit = s.step(2, true, ms(12));
        assert_eq!(
            hit,
            Some(Hit {
                served: Served::Bfcache,
                wait: Some(ms(12))
            })
        );
        let hit = s.report(2, &load(LoadKind::Navigate, 10, 40, 600));
        assert_eq!(hit.map(|h| h.served), Some(Served::Cold));
    }

    #[test]
    fn a_tab_loaded_ahead_ignores_covers_and_forgets_on_close() {
        let t0 = Instant::now();
        let mut s = Serving::default();
        s.ahead(4, Served::AheadHover);
        s.covered(4);
        s.committed(4, t0);
        assert_eq!(s.shown(4, t0).map(|h| h.served), Some(Served::AheadHover));
        s.ahead(5, Served::AheadHover);
        s.closed(5);
        assert_eq!(s.committed(5, t0), None);
        assert_eq!(s.shown(5, t0), None);
        s.ahead(6, Served::AheadCommandbar);
        s.failed(6);
        assert_eq!(s.shown(6, t0), None);
    }

    #[test]
    fn tallies_count_every_page_and_time_only_known_waits() {
        let mut t = ServedTally::default();
        t.record(Served::Frame, None);
        t.record(Served::Cold, Some(ms(900)));
        t.record(Served::Cold, Some(ms(1100)));
        let mut sum = ServedTally::default();
        sum.merge(&t);
        sum.merge(&t);
        assert_eq!(sum.total(), 6);
        assert_eq!(sum.count(Served::Cold), 4);
        assert!(!sum.waits.contains_key(&Served::Frame));
        assert_eq!(sum.waits[&Served::Cold].count, 4);
    }

    #[test]
    fn names_match_the_serialized_form() -> Result<(), serde_json::Error> {
        for s in Served::ALL {
            assert_eq!(serde_json::to_string(&s)?, format!("\"{}\"", s.name()));
        }
        Ok(())
    }
}
