//! Follows each unloaded tab until the human comes back to it and its page has
//! loaded again, and counts the tab switches in between.
//!
//! Plain data over [`Instant`]s, generic over the tab's ID, so it is tested with no
//! browser. The shell feeds it as tabs hide, unload, show and load.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::time::{Duration, Instant};

use super::Reason;

/// A return still loading after this long is dropped, such as a tab closed mid-load.
const GIVE_UP: Duration = Duration::from_secs(300);

/// One time the human came back to an unloaded tab, once its page loaded again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Return {
    /// Why the tab had unloaded.
    pub reason: Reason,
    /// How long the tab was off screen before the human came back.
    pub away: Duration,
    /// How long of that it was unloaded.
    pub unloaded: Duration,
    /// From coming back to the page committing: the blank wait. None if the load
    /// ended without a commit.
    pub commit: Option<Duration>,
    /// From coming back to the load ending.
    pub done: Duration,
}

/// What showing a tab was.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shown {
    /// The human switched to a tab shown before, not one just opened.
    pub switch: bool,
    /// The tab had unloaded, so its page loads again now.
    pub returning: bool,
}

#[derive(Debug, Clone, Copy)]
struct Gone {
    reason: Reason,
    hidden: Instant,
    unloaded: Instant,
}

#[derive(Debug, Clone, Copy)]
struct Coming {
    reason: Reason,
    away: Duration,
    unloaded: Duration,
    shown: Instant,
    commit: Option<Duration>,
}

/// Unloaded tabs and tabs loading again, by tab.
#[derive(Debug)]
pub struct Returns<K> {
    /// Loaded tabs off screen, and when they left.
    hidden: HashMap<K, Instant>,
    /// Unloaded tabs.
    gone: HashMap<K, Gone>,
    /// Tabs the human came back to, loading again.
    coming: HashMap<K, Coming>,
    /// Tabs shown at least once, so a first show is not a switch.
    seen: HashSet<K>,
}

impl<K> Default for Returns<K> {
    fn default() -> Self {
        Self {
            hidden: HashMap::new(),
            gone: HashMap::new(),
            coming: HashMap::new(),
            seen: HashSet::new(),
        }
    }
}

impl<K: Copy + Eq + Hash> Returns<K> {
    /// The tab left the screen at `now`.
    pub fn hidden(&mut self, tab: K, now: Instant) {
        self.hidden.insert(tab, now);
    }

    /// The tab gave its page back at `now`, for `reason`.
    pub fn unloaded(&mut self, tab: K, reason: Reason, now: Instant) {
        let hidden = self.hidden.remove(&tab).unwrap_or(now);
        self.coming.remove(&tab);
        self.gone.insert(
            tab,
            Gone {
                reason,
                hidden,
                unloaded: now,
            },
        );
    }

    /// The tab came on screen at `now`.
    pub fn shown(&mut self, tab: K, now: Instant) -> Shown {
        let switch = !self.seen.insert(tab);
        self.hidden.remove(&tab);
        let Some(gone) = self.gone.remove(&tab) else {
            return Shown {
                switch,
                returning: false,
            };
        };
        self.coming.insert(
            tab,
            Coming {
                reason: gone.reason,
                away: now.saturating_duration_since(gone.hidden),
                unloaded: now.saturating_duration_since(gone.unloaded),
                shown: now,
                commit: None,
            },
        );
        Shown {
            switch,
            returning: true,
        }
    }

    /// The tab's main frame committed a document at `now`.
    pub fn committed(&mut self, tab: K, now: Instant) {
        if let Some(coming) = self.coming.get_mut(&tab) {
            coming
                .commit
                .get_or_insert(now.saturating_duration_since(coming.shown));
        }
    }

    /// The tab stopped loading at `now`. A tab loading again after a return is
    /// done once it has committed.
    pub fn loaded(&mut self, tab: K, now: Instant) -> Option<Return> {
        let coming = *self.coming.get(&tab)?;
        let done = now.saturating_duration_since(coming.shown);
        if done > GIVE_UP {
            self.coming.remove(&tab);
            return None;
        }
        // The new browser stops loading its blank start before the page commits.
        coming.commit?;
        self.coming.remove(&tab);
        Some(Return {
            reason: coming.reason,
            away: coming.away,
            unloaded: coming.unloaded,
            commit: coming.commit,
            done,
        })
    }

    /// The tab's page failed to load. Its return is not timed.
    pub fn failed(&mut self, tab: K) {
        self.coming.remove(&tab);
    }

    /// The tab closed. Forget it.
    pub fn closed(&mut self, tab: K) {
        self.hidden.remove(&tab);
        self.gone.remove(&tab);
        self.coming.remove(&tab);
        self.seen.remove(&tab);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn coming_back_times_the_wait_and_the_time_away() {
        let t = Instant::now();
        let mut r = Returns::default();
        assert_eq!(r.shown(1, t), Shown::default());
        r.hidden(1, t + s(10));
        r.unloaded(1, Reason::Idle, t + s(610));
        let shown = r.shown(1, t + s(1210));
        assert_eq!(
            shown,
            Shown {
                switch: true,
                returning: true
            }
        );
        // The blank start stops loading before the page commits.
        assert_eq!(r.loaded(1, t + s(1210) + ms(5)), None);
        r.committed(1, t + s(1210) + ms(300));
        r.committed(1, t + s(1210) + ms(500));
        let back = r.loaded(1, t + s(1210) + ms(1200));
        assert_eq!(
            back,
            Some(Return {
                reason: Reason::Idle,
                away: s(1200),
                unloaded: s(600),
                commit: Some(ms(300)),
                done: ms(1200),
            })
        );
        assert_eq!(r.loaded(1, t + s(1300)), None);
    }

    #[test]
    fn loaded_tabs_are_switches_that_cost_nothing() {
        let t = Instant::now();
        let mut r = Returns::default();
        r.shown(1, t);
        r.shown(2, t);
        r.hidden(1, t);
        let shown = r.shown(1, t + s(5));
        assert_eq!(
            shown,
            Shown {
                switch: true,
                returning: false
            }
        );
        r.committed(1, t + s(6));
        assert_eq!(r.loaded(1, t + s(7)), None);
    }

    #[test]
    fn an_unload_with_no_hide_counts_away_from_the_unload() {
        let t = Instant::now();
        let mut r = Returns::default();
        r.unloaded(3, Reason::Pressure, t);
        r.shown(3, t + s(90));
        r.committed(3, t + s(91));
        let back = r.loaded(3, t + s(92));
        assert_eq!(
            back.map(|b| (b.reason, b.away)),
            Some((Reason::Pressure, s(90)))
        );
    }

    #[test]
    fn closed_failed_and_stale_returns_are_dropped() {
        let t = Instant::now();
        let mut r = Returns::default();
        r.unloaded(1, Reason::Idle, t);
        r.closed(1);
        r.shown(1, t);
        assert_eq!(r.loaded(1, t), None);

        r.unloaded(2, Reason::Idle, t);
        r.shown(2, t);
        r.failed(2);
        assert_eq!(r.loaded(2, t + s(1)), None);

        r.unloaded(3, Reason::Idle, t);
        r.shown(3, t);
        r.committed(3, t + s(1));
        assert_eq!(r.loaded(3, t + s(301)), None);
    }
}
