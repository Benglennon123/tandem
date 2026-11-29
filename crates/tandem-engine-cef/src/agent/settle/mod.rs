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
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

#[cfg(all(feature = "cef", target_os = "macos"))]
mod watch;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use serde_json::Value;

/// How long nothing may change before the page counts as settled.
pub(crate) const QUIET: Duration = Duration::from_millis(150);

/// The longest a settle waits, however busy the page is.
pub(crate) const CAP: Duration = Duration::from_millis(2_000);

/// The longest a settle waits while a frame is loading, as after a click on a link.
pub(crate) const LOAD_CAP: Duration = Duration::from_millis(10_000);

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
    loading: HashSet<String>,
    requests: HashMap<String, Instant>,
    layout: Option<(u64, u64)>,
}

impl Settle {
    /// Starts a settle at `now`, just after the action's input was sent.
    pub(crate) fn new(now: Instant) -> Settle {
        Settle {
            started: now,
            last_change: now,
            loading: HashSet::new(),
            requests: HashMap::new(),
            layout: None,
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

    /// A frame started or stopped loading.
    pub(crate) fn loading(&mut self, frame: &str, loading: bool, now: Instant) {
        if loading {
            self.loading.insert(frame.to_owned());
        } else {
            self.loading.remove(frame);
        }
        self.last_change = now;
    }

    /// A layout sample: Chromium's `LayoutCount` and `Nodes` from
    /// `Performance.getMetrics`. A change from the last sample counts as a change.
    pub(crate) fn layout(&mut self, sample: (u64, u64), now: Instant) {
        if self.layout.is_some_and(|last| last != sample) {
            self.last_change = now;
        }
        self.layout = Some(sample);
    }

    /// Feeds one DevTools event in. Events that say nothing about settling are ignored.
    pub(crate) fn feed(&mut self, method: &str, params: &Value, now: Instant) {
        let text = |key: &str| params.get(key).and_then(Value::as_str).unwrap_or_default();
        match method {
            "Network.requestWillBeSent" => self.request_started(text("requestId"), now),
            "Network.loadingFinished" | "Network.loadingFailed" => {
                self.request_finished(text("requestId"), now);
            }
            "Page.frameStartedLoading" => self.loading(text("frameId"), true, now),
            "Page.frameStoppedLoading" => self.loading(text("frameId"), false, now),
            "Page.frameNavigated" | "Page.navigatedWithinDocument" | "DOM.documentUpdated" => {
                self.changed(now);
            }
            _ => {}
        }
    }
    /// Whether the page has settled at `now`.
    pub(crate) fn poll(&self, now: Instant) -> Poll {
        let elapsed = now.saturating_duration_since(self.started);
        let cap = if self.loading.is_empty() {
            CAP
        } else {
            LOAD_CAP
        };
        let Some(cap_left) = cap.checked_sub(elapsed).filter(|d| !d.is_zero()) else {
            return Poll::Capped;
        };
        if !self.loading.is_empty() {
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

/// The layout sample in a `Performance.getMetrics` result: `LayoutCount` and `Nodes`.
pub(crate) fn layout_sample(reply: &Value) -> Option<(u64, u64)> {
    let metric =
        |name: &str| {
            reply.get("metrics")?.as_array()?.iter().find_map(|m| {
                (m.get("name")?.as_str()? == name).then(|| m.get("value")?.as_f64())?
            })
        };
    // Counts, so whole and small. The casts cannot lose anything that matters.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let sample = (metric("LayoutCount")? as u64, metric("Nodes")? as u64);
    Some(sample)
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
    fn loading_waits_until_the_load_cap() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        s.loading("main", true, t0);
        assert_eq!(s.poll(t0 + ms(500)), Poll::Wait(ms(9_500)));
        assert_eq!(s.poll(t0 + LOAD_CAP), Poll::Capped);
        s.loading("main", false, t0 + ms(600));
        assert_eq!(s.poll(t0 + ms(750)), Poll::Settled);
    }

    #[test]
    fn events_feed_requests_loads_and_changes() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        let id = serde_json::json!({ "requestId": "7", "frameId": "F" });
        s.feed("Network.requestWillBeSent", &id, t0);
        s.feed("Page.frameStartedLoading", &id, t0);
        assert!(matches!(s.poll(t0 + ms(900)), Poll::Wait(_)));
        s.feed("Page.frameStoppedLoading", &id, t0 + ms(900));
        s.feed("Network.loadingFailed", &id, t0 + ms(950));
        assert_eq!(s.poll(t0 + ms(1_050)), Poll::Wait(ms(50)));
        s.feed("Page.navigatedWithinDocument", &id, t0 + ms(1_050));
        s.feed("Console.messageAdded", &id, t0 + ms(1_150));
        assert_eq!(s.poll(t0 + ms(1_200)), Poll::Settled);
    }

    #[test]
    fn layout_samples_read_from_performance_metrics() {
        let reply = serde_json::json!({ "metrics": [
            { "name": "Nodes", "value": 120.0 },
            { "name": "LayoutCount", "value": 7.0 },
        ] });
        assert_eq!(layout_sample(&reply), Some((7, 120)));
        assert_eq!(layout_sample(&serde_json::json!({ "metrics": [] })), None);
    }

    #[test]
    fn a_layout_change_restarts_the_window_but_the_first_sample_does_not() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        s.layout((3, 100), t0 + ms(140));
        assert_eq!(s.poll(t0 + QUIET), Poll::Settled);
        s.layout((4, 100), t0 + ms(160));
        assert_eq!(s.poll(t0 + ms(200)), Poll::Wait(ms(110)));
        s.layout((4, 100), t0 + ms(300));
        assert_eq!(s.poll(t0 + ms(310)), Poll::Settled);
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
