//! The requests an agent's page has in flight, from DevTools `Network` events, kept
//! for the page's life.
//!
//! It answers one question: has the page settled, with nothing left to load? A
//! `waitFor` that times out says so, so the agent stops waiting for what will not
//! come. A request in flight longer than [`LONG_LIVED`] stops counting, since long
//! polls and streams never end.

#[cfg(all(feature = "cef", target_os = "macos"))]
mod watch;

#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) use watch::Tracked;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::Value;

/// A request in flight this long is a long poll or a stream, not a load.
pub(crate) const LONG_LIVED: Duration = Duration::from_secs(5);

/// The shortest quiet that counts as settled.
pub(crate) const SETTLED: Duration = Duration::from_secs(1);

/// What the page's network is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Network {
    /// Requests are loading, this many.
    Busy(usize),
    /// Nothing has loaded or finished for this long.
    Quiet(Duration),
    /// Events were lost, so it cannot say yet.
    Unknown,
}

/// The page's requests in flight, by DevTools `requestId`, with when each started and
/// the frame that sent it.
#[derive(Debug, Clone)]
pub(crate) struct Inflight {
    requests: HashMap<String, (Instant, String)>,
    /// When a request last started or ended.
    last_activity: Instant,
    /// Until then the count may be missing requests, after events were lost.
    unsure_until: Option<Instant>,
}

impl Inflight {
    /// Starts tracking at `now`, when `Network` events were turned on. A request that
    /// started before then is not seen, so the count is unsure for a while.
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            requests: HashMap::new(),
            last_activity: now,
            unsure_until: Some(now + LONG_LIVED),
        }
    }

    /// Starts tracking at `now`, just before a new document loads. Nothing of the page
    /// can have started unseen.
    pub(crate) fn from_load(now: Instant) -> Self {
        Self {
            unsure_until: None,
            ..Self::new(now)
        }
    }

    /// Feeds one DevTools event in. Others are ignored.
    pub(crate) fn feed(&mut self, method: &str, params: &Value, now: Instant) {
        let id = params
            .get("requestId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let frame = params
            .get("frameId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match method {
            "Network.requestWillBeSent" => {
                // A redirect sends this again with the same ID and keeps its start.
                self.requests
                    .entry(id.to_owned())
                    .or_insert_with(|| (now, frame.to_owned()));
                self.last_activity = now;
            }
            // A frame gone from the page, or moved to its own process, which ends its
            // requests in its own session. Either way they are not the page's now.
            "Page.frameDetached" => {
                let before = self.requests.len();
                self.requests.retain(|_, (_, f)| f != frame);
                if self.requests.len() != before {
                    self.last_activity = now;
                }
            }
            "Network.loadingFinished" | "Network.loadingFailed"
                if self.requests.remove(id).is_some() =>
            {
                self.last_activity = now;
            }
            _ => {}
        }
    }

    /// Some events were lost. What was in flight is no longer known.
    pub(crate) fn lagged(&mut self, now: Instant) {
        self.requests.clear();
        self.last_activity = now;
        self.unsure_until = Some(now + LONG_LIVED);
    }

    /// What the network is doing at `now`.
    pub(crate) fn state(&self, now: Instant) -> Network {
        let loading = self
            .requests
            .values()
            .filter(|(start, _)| now.saturating_duration_since(*start) < LONG_LIVED)
            .count();
        if loading > 0 {
            return Network::Busy(loading);
        }
        if self.unsure_until.is_some_and(|until| now < until) {
            return Network::Unknown;
        }
        Network::Quiet(now.saturating_duration_since(self.last_activity))
    }
}

impl Network {
    /// The sentence that follows a `waitFor` timeout: the page settled, so what it
    /// shows is all there is, or it is still loading.
    pub(crate) fn after_timeout(self) -> String {
        match self {
            Network::Quiet(quiet) if quiet >= SETTLED => format!(
                "The page has settled, with no request in flight for {} s. Waiting longer will not change it",
                quiet.as_secs()
            ),
            Network::Busy(1) => {
                "1 request is still loading. Take a snapshot to see the page".into()
            }
            Network::Busy(n) => {
                format!("{n} requests are still loading. Take a snapshot to see the page")
            }
            _ => "Take a snapshot to see the page".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn sent(i: &mut Inflight, id: &str, at: Instant) {
        i.feed("Network.requestWillBeSent", &json!({ "requestId": id }), at);
    }

    fn done(i: &mut Inflight, id: &str, at: Instant) {
        i.feed("Network.loadingFinished", &json!({ "requestId": id }), at);
    }

    #[test]
    fn it_is_unsure_until_it_has_watched_a_while() {
        let t0 = Instant::now();
        let i = Inflight::new(t0);
        assert_eq!(i.state(t0 + ms(100)), Network::Unknown);
        assert_eq!(i.state(t0 + LONG_LIVED), Network::Quiet(LONG_LIVED));
    }

    #[test]
    fn watching_from_a_load_is_sure_at_once() {
        let t0 = Instant::now();
        let i = Inflight::from_load(t0);
        assert_eq!(i.state(t0 + ms(100)), Network::Quiet(ms(100)));
    }

    #[test]
    fn requests_in_flight_make_it_busy_until_they_end() {
        let t0 = Instant::now();
        let mut i = Inflight::new(t0);
        let t = t0 + LONG_LIVED;
        sent(&mut i, "1", t);
        sent(&mut i, "2", t);
        sent(&mut i, "2", t + ms(10));
        assert_eq!(i.state(t + ms(50)), Network::Busy(2));
        done(&mut i, "1", t + ms(100));
        i.feed(
            "Network.loadingFailed",
            &json!({ "requestId": "2" }),
            t + ms(200),
        );
        assert_eq!(i.state(t + ms(1200)), Network::Quiet(ms(1000)));
        // An end it never saw the start of changes nothing.
        done(&mut i, "9", t + ms(1300));
        assert_eq!(i.state(t + ms(1400)), Network::Quiet(ms(1200)));
    }

    #[test]
    fn a_frame_that_moves_to_its_own_process_takes_its_requests() {
        let t0 = Instant::now();
        let mut i = Inflight::from_load(t0);
        let sent_by = |id: &str, frame: &str| json!({ "requestId": id, "frameId": frame });
        i.feed("Network.requestWillBeSent", &sent_by("doc", "F"), t0);
        i.feed("Network.requestWillBeSent", &sent_by("img", "main"), t0);
        assert_eq!(i.state(t0 + ms(10)), Network::Busy(2));
        let swap = json!({ "frameId": "F", "reason": "swap" });
        i.feed("Page.frameDetached", &swap, t0 + ms(20));
        assert_eq!(i.state(t0 + ms(30)), Network::Busy(1));
    }

    #[test]
    fn a_long_poll_stops_counting() {
        let t0 = Instant::now();
        let mut i = Inflight::new(t0);
        sent(&mut i, "poll", t0 + ms(10));
        assert_eq!(i.state(t0 + ms(500)), Network::Busy(1));
        let later = t0 + ms(10) + LONG_LIVED + SETTLED;
        assert_eq!(i.state(later), Network::Quiet(LONG_LIVED + SETTLED));
    }

    #[test]
    fn lost_events_make_it_unsure_again() {
        let t0 = Instant::now();
        let mut i = Inflight::new(t0);
        sent(&mut i, "1", t0 + LONG_LIVED);
        i.lagged(t0 + LONG_LIVED + ms(10));
        assert_eq!(i.state(t0 + LONG_LIVED + ms(20)), Network::Unknown);
    }

    #[test]
    fn a_timeout_says_whether_the_page_settled() {
        let settled = Network::Quiet(Duration::from_millis(9_400)).after_timeout();
        assert_eq!(
            settled,
            "The page has settled, with no request in flight for 9 s. Waiting longer will not change it"
        );
        assert!(
            Network::Busy(2)
                .after_timeout()
                .starts_with("2 requests are still loading")
        );
        assert_eq!(
            Network::Quiet(ms(300)).after_timeout(),
            "Take a snapshot to see the page"
        );
        assert_eq!(
            Network::Unknown.after_timeout(),
            "Take a snapshot to see the page"
        );
    }
}
