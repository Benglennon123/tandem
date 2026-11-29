//! When the page has settled after an action, without fixed sleeps.
//!
//! The page has settled when the main frame is not loading, no request it cares about
//! is in flight, and nothing has changed for a short quiet window. A request in flight
//! longer than [`STALE_REQUEST`] stops counting, since long polls and streams never
//! end. However busy the page stays, the wait ends at [`CAP`].
//!
//! The driver feeds events in as they arrive: network requests from the `Network`
//! domain, layout and DOM changes, and main frame loads. Between events it asks
//! [`Settle::poll`], which says how long it may wait for the next one.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long nothing may change before the page counts as settled.
pub(crate) const QUIET: Duration = Duration::from_millis(150);

/// The longest a settle waits, however busy the page is.
pub(crate) const CAP: Duration = Duration::from_millis(2_000);

/// A request in flight this long no longer holds the settle up.
pub(crate) const STALE_REQUEST: Duration = Duration::from_millis(800);

/// What [`Settle::poll`] decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Poll {
    /// Not settled yet. Poll again after an event, or after this long at most.
    Wait(Duration),
    /// Settled: quiet for the whole window.
    Settled,
    /// The cap ran out first. The result returns anyway, with the page as it is.
    Capped,
}

/// One settle, from the moment an action was sent.
#[derive(Debug, Clone)]
pub(crate) struct Settle {
    started: Instant,
    last_change: Instant,
    loading: bool,
    requests: HashMap<String, Instant>,
}

impl Settle {
    /// Starts a settle at `now`, just after the action's input was sent.
    pub(crate) fn new(now: Instant) -> Settle {
        Settle {
            started: now,
            last_change: now,
            loading: false,
            requests: HashMap::new(),
        }
    }

    /// A request started. Its ID is the DevTools `requestId`.
    pub(crate) fn request_started(&mut self, id: impl Into<String>, now: Instant) {
        self.requests.insert(id.into(), now);
        self.last_change = now;
    }

    /// A request finished or failed.
    pub(crate) fn request_finished(&mut self, id: &str, now: Instant) {
        if self.requests.remove(id).is_some() {
            self.last_change = now;
        }
    }

    /// The DOM or layout changed, or a frame navigated.
    pub(crate) fn changed(&mut self, now: Instant) {
        self.last_change = now;
    }

    /// The main frame started or stopped loading.
    pub(crate) fn loading(&mut self, loading: bool, now: Instant) {
        self.loading = loading;
        self.last_change = now;
    }

    /// Whether the page has settled at `now`.
    pub(crate) fn poll(&self, now: Instant) -> Poll {
        let elapsed = now.saturating_duration_since(self.started);
        let Some(cap_left) = CAP.checked_sub(elapsed).filter(|d| !d.is_zero()) else {
            return Poll::Capped;
        };
        if self.loading {
            return Poll::Wait(cap_left);
        }
        let busy_until = self
            .requests
            .values()
            .map(|&start| start + STALE_REQUEST)
            .filter(|&stale| stale > now)
            .max();
        if let Some(until) = busy_until {
            return Poll::Wait((until - now).min(cap_left));
        }
        let quiet_at = self.last_change + QUIET;
        if now >= quiet_at {
            return Poll::Settled;
        }
        Poll::Wait((quiet_at - now).min(cap_left))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_page_that_does_nothing_settles_after_the_quiet_window() {
        let t0 = Instant::now();
        let s = Settle::new(t0);
        assert_eq!(s.poll(t0), Poll::Wait(QUIET));
        assert_eq!(s.poll(t0 + ms(100)), Poll::Wait(ms(50)));
        assert_eq!(s.poll(t0 + QUIET), Poll::Settled);
    }

    #[test]
    fn a_change_restarts_the_quiet_window() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        s.changed(t0 + ms(120));
        assert_eq!(s.poll(t0 + ms(200)), Poll::Wait(ms(70)));
        assert_eq!(s.poll(t0 + ms(270)), Poll::Settled);
    }

    #[test]
    fn requests_in_flight_hold_the_settle() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        s.request_started("1", t0 + ms(10));
        assert_eq!(s.poll(t0 + ms(400)), Poll::Wait(ms(410)));
        s.request_finished("1", t0 + ms(500));
        assert_eq!(s.poll(t0 + ms(600)), Poll::Wait(ms(50)));
        assert_eq!(s.poll(t0 + ms(650)), Poll::Settled);
    }

    #[test]
    fn an_unknown_request_finishing_is_no_change() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        s.request_finished("ghost", t0 + ms(140));
        assert_eq!(s.poll(t0 + QUIET), Poll::Settled);
    }

    #[test]
    fn a_long_poll_stops_counting_once_stale() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        s.request_started("stream", t0);
        assert!(matches!(s.poll(t0 + ms(700)), Poll::Wait(_)));
        assert_eq!(s.poll(t0 + STALE_REQUEST), Poll::Settled);
    }

    #[test]
    fn loading_waits_until_the_cap() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        s.loading(true, t0);
        assert_eq!(s.poll(t0 + ms(500)), Poll::Wait(ms(1_500)));
        assert_eq!(s.poll(t0 + CAP), Poll::Capped);
        s.loading(false, t0 + ms(600));
        assert_eq!(s.poll(t0 + ms(750)), Poll::Settled);
    }

    #[test]
    fn a_busy_page_is_capped() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        for i in 0..40u64 {
            s.changed(t0 + ms(i * 50));
        }
        assert_eq!(s.poll(t0 + ms(1_990)), Poll::Wait(ms(10)));
        assert_eq!(s.poll(t0 + ms(2_500)), Poll::Capped);
    }
}
