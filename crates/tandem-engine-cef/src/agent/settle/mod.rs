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
//!
//! Some pages change late, after a timer or a debounce: a feed that loads more at
//! the end of a scroll, or a page that says it is loading. When that is likely, the
//! driver calls [`Settle::expect_change`] once, and the settle waits up to [`LATE`]
//! for a first change before it counts the page as settled.
//!
//! A click, a choice or a scroll shows its effect at once, if it has one. After such
//! an input, set with [`Settle::quick`], a page that shows no change at all for
//! [`STILL`] and then through its next frame has settled, without the whole quiet
//! window. Once anything changes, the usual window applies.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

#[cfg(all(feature = "cef", target_os = "macos"))]
mod watch;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use serde_json::Value;

/// How long nothing may change before the page counts as settled.
pub(crate) const QUIET: Duration = Duration::from_millis(150);

/// The quiet window after a document's `load`. Requests the page started while it
/// loaded are already counted, and a page that says it is loading waits for a late
/// change, so a short window is enough.
pub(crate) const LOAD_QUIET: Duration = Duration::from_millis(50);

/// How long a page that shows no change after a quick input is watched before its
/// next frame is checked.
pub(crate) const STILL: Duration = Duration::from_millis(50);

/// Runs in the page and resolves once its next frame is drawn and a task after it has
/// run, so style, layout and timers of zero the input queued have all run. A hidden
/// page draws no frames, so it resolves after 100 ms at most.
pub(crate) const FRAME_FN: &str =
    "new Promise((r) => { requestAnimationFrame(() => setTimeout(r, 0)); setTimeout(r, 100); })";

/// The longest a settle waits, however busy the page is.
pub(crate) const CAP: Duration = Duration::from_millis(2_000);

/// The longest a settle waits while a frame is loading, as after a click on a link.
pub(crate) const LOAD_CAP: Duration = Duration::from_millis(10_000);

/// How long a settle that expects a late change waits for it.
pub(crate) const LATE: Duration = Duration::from_millis(1_000);

/// Runs in the page and says whether it shows that it is still loading: a busy region,
/// a progress bar, or a short visible text that starts with "Loading", as an SPA shell
/// or a feed's last line does. It reads at most 2,000 text nodes.
pub(crate) const LOADING_FN: &str = r#"(() => {
  const seen = (el) => !!el && el.getClientRects().length > 0;
  const busy = document.querySelector('[aria-busy="true"], [role="progressbar"], progress');
  if (seen(busy)) return true;
  if (!document.body) return false;
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n, i = 0; (n = walk.nextNode()) && i < 2000; i++) {
    const t = n.data.trim();
    if (t.length <= 40 && /^loading\b/i.test(t) && seen(n.parentElement)) return true;
  }
  return false;
})()"#;

/// A request in flight this long no longer holds the settle up.
pub(crate) const STALE_REQUEST: Duration = Duration::from_millis(800);

/// What [`Settle::poll`] decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Poll {
    /// Not settled yet. Poll again after an event, or after this long at most.
    Wait(Duration),
    /// Settled: quiet for the whole window.
    Settled,
    /// Nothing has changed since a quick input. Check the page's next frame with
    /// [`FRAME_FN`], then call [`Settle::frame_drawn`].
    Frame,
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
    /// The frame that sent each request, by `requestId`, when the event said.
    senders: HashMap<String, String>,
    layout: Option<(u64, u64)>,
    /// From when a late change is expected, and until when.
    expect: Option<(Instant, Instant)>,
    quiet: Duration,
    /// Whether the input was quick, as in [`Settle::quick`].
    quick: bool,
    /// Whether anything changed since the wait started.
    stirred: bool,
    /// Whether a frame was drawn after [`STILL`].
    drawn: bool,
}

impl Settle {
    /// Starts a settle at `now`, just after the action's input was sent.
    pub(crate) fn new(now: Instant) -> Settle {
        Settle {
            started: now,
            last_change: now,
            loading: HashSet::new(),
            requests: HashMap::new(),
            senders: HashMap::new(),
            layout: None,
            expect: None,
            quiet: QUIET,
            quick: false,
            stirred: false,
            drawn: false,
        }
    }

    /// Uses [`LOAD_QUIET`], for a settle after a document's `load`.
    pub(crate) fn after_load(&mut self) {
        self.quiet = LOAD_QUIET;
    }

    /// Says the input was a click, a choice or a scroll, whose effects start at once.
    /// If nothing changes for [`STILL`] and through the next frame, the page has
    /// settled. Typing and hovering are not quick, since pages debounce them.
    pub(crate) fn quick(&mut self) {
        self.quick = true;
    }

    /// The frame [`Poll::Frame`] asked for was drawn. Changes it brought are fed in
    /// before the next poll.
    pub(crate) fn frame_drawn(&mut self) {
        self.drawn = true;
    }

    /// Something changed at `now`.
    fn touch(&mut self, now: Instant) {
        self.last_change = now;
        self.stirred = true;
    }

    /// Expects a change from `now`, as on a page that loads more late. Until one comes
    /// the page has not settled, for [`LATE`] at most. Once it comes, the settle goes
    /// on as usual, with its cap counted afresh from `now`.
    pub(crate) fn expect_change(&mut self, now: Instant) {
        self.expect = Some((now, now + LATE));
    }

    /// Whether a late change was expected already, so it is expected only once.
    pub(crate) fn expected(&self) -> bool {
        self.expect.is_some()
    }

    /// Starts the wait at `now`, once the action's input is sent: the quiet window and
    /// the cap count from here. Requests and loads seen since the watch began stay.
    pub(crate) fn restart(&mut self, now: Instant) {
        self.started = now;
        self.last_change = now;
        self.stirred = false;
        self.drawn = false;
    }

    /// A request started. Its ID is the DevTools `requestId`.
    pub(crate) fn request_started(&mut self, id: impl Into<String>, now: Instant) {
        self.requests.insert(id.into(), now);
        self.touch(now);
    }

    /// A request finished or failed.
    pub(crate) fn request_finished(&mut self, id: &str, now: Instant) {
        self.senders.remove(id);
        if self.requests.remove(id).is_some() {
            self.touch(now);
        }
    }

    /// The DOM or layout changed, or a frame navigated.
    pub(crate) fn changed(&mut self, now: Instant) {
        self.touch(now);
    }

    /// A frame started or stopped loading.
    pub(crate) fn loading(&mut self, frame: &str, loading: bool, now: Instant) {
        if loading {
            self.loading.insert(frame.to_owned());
        } else {
            self.loading.remove(frame);
        }
        self.touch(now);
    }

    /// A layout sample: Chromium's `LayoutCount` and `Nodes` from
    /// `Performance.getMetrics`. A change from the last sample counts as a change.
    pub(crate) fn layout(&mut self, sample: (u64, u64), now: Instant) {
        if self.layout.is_some_and(|last| last != sample) {
            self.touch(now);
        }
        self.layout = Some(sample);
    }

    /// Feeds one DevTools event in. Events that say nothing about settling are ignored.
    pub(crate) fn feed(&mut self, method: &str, params: &Value, now: Instant) {
        let text = |key: &str| params.get(key).and_then(Value::as_str).unwrap_or_default();
        match method {
            "Network.requestWillBeSent" => {
                self.request_started(text("requestId"), now);
                self.senders
                    .insert(text("requestId").to_owned(), text("frameId").to_owned());
            }
            "Network.loadingFinished" | "Network.loadingFailed" => {
                self.request_finished(text("requestId"), now);
            }
            "Page.frameStartedLoading" => self.loading(text("frameId"), true, now),
            // A cross-site frame that moves to its own process detaches here, with
            // reason "swap", and stops loading in its own session, which this page's
            // session never hears.
            "Page.frameStoppedLoading" => self.loading(text("frameId"), false, now),
            // The frame's requests end in its own session too.
            "Page.frameDetached" => {
                let frame = text("frameId");
                self.loading(frame, false, now);
                let gone: Vec<String> = self
                    .senders
                    .iter()
                    .filter(|(_, f)| *f == frame)
                    .map(|(id, _)| id.clone())
                    .collect();
                for id in gone {
                    self.request_finished(&id, now);
                }
            }
            "Page.frameNavigated" | "Page.navigatedWithinDocument" | "DOM.documentUpdated" => {
                self.changed(now);
            }
            _ => {}
        }
    }
    /// Whether the page has settled at `now`.
    pub(crate) fn poll(&self, now: Instant) -> Poll {
        let mut started = self.started;
        if let Some((from, until)) = self.expect {
            if self.last_change <= from && self.requests.is_empty() {
                // Nothing came yet. The page as it is counts as settled once it is late.
                return match until.checked_duration_since(now) {
                    Some(left) if !left.is_zero() => Poll::Wait(left),
                    _ => Poll::Settled,
                };
            }
            started = from;
        }
        let elapsed = now.saturating_duration_since(started);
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
        if self.quick && !self.stirred && self.expect.is_none() {
            if self.drawn {
                return Poll::Settled;
            }
            let still_at = self.last_change + STILL;
            if now >= still_at {
                return Poll::Frame;
            }
            return Poll::Wait((still_at - now).min(cap_left));
        }
        let quiet_at = self.last_change + self.quiet;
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
    fn a_quick_input_that_changes_nothing_settles_after_a_still_frame() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        s.quick();
        assert_eq!(s.poll(t0), Poll::Wait(STILL));
        assert_eq!(s.poll(t0 + STILL), Poll::Frame);
        s.frame_drawn();
        assert_eq!(s.poll(t0 + ms(60)), Poll::Settled);
    }

    #[test]
    fn a_quick_input_that_changes_the_page_waits_the_whole_window() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        s.quick();
        s.layout((1, 10), t0);
        s.layout((2, 10), t0 + ms(30));
        assert_eq!(s.poll(t0 + STILL), Poll::Wait(ms(130)));
        assert_eq!(s.poll(t0 + ms(180)), Poll::Settled);
    }

    #[test]
    fn a_change_in_the_checked_frame_waits_the_whole_window() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        s.quick();
        assert_eq!(s.poll(t0 + STILL), Poll::Frame);
        s.changed(t0 + ms(58));
        s.frame_drawn();
        assert_eq!(s.poll(t0 + ms(60)), Poll::Wait(ms(148)));
        assert_eq!(s.poll(t0 + ms(208)), Poll::Settled);
    }

    #[test]
    fn a_quick_input_still_waits_for_its_requests() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        s.quick();
        s.request_started("1", t0 + ms(5));
        assert_eq!(s.poll(t0 + STILL), Poll::Wait(ms(755)));
    }

    #[test]
    fn a_quick_wait_starts_afresh_at_the_input() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        s.quick();
        s.changed(t0 + ms(5));
        s.restart(t0 + ms(10));
        assert_eq!(s.poll(t0 + ms(10) + STILL), Poll::Frame);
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
    fn a_frame_that_moves_to_its_own_process_stops_holding_the_settle() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        s.feed(
            "Page.frameStartedLoading",
            &serde_json::json!({ "frameId": "F" }),
            t0,
        );
        s.feed(
            "Network.requestWillBeSent",
            &serde_json::json!({ "requestId": "doc", "frameId": "F" }),
            t0 + ms(400),
        );
        assert_eq!(s.poll(t0 + ms(500)), Poll::Wait(ms(9_500)));
        s.feed(
            "Page.frameDetached",
            &serde_json::json!({ "frameId": "F", "reason": "swap" }),
            t0 + ms(600),
        );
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
    fn an_expected_change_holds_the_settle_until_it_comes() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        assert_eq!(s.poll(t0 + QUIET), Poll::Settled);
        assert!(!s.expected());
        s.expect_change(t0 + QUIET);
        assert!(s.expected());
        assert_eq!(s.poll(t0 + ms(400)), Poll::Wait(ms(750)));
        s.changed(t0 + ms(650));
        assert_eq!(s.poll(t0 + ms(700)), Poll::Wait(ms(100)));
        assert_eq!(s.poll(t0 + ms(800)), Poll::Settled);
    }

    #[test]
    fn an_expected_change_that_never_comes_ends_late_not_capped() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        s.expect_change(t0 + ms(1_900));
        assert_eq!(s.poll(t0 + ms(2_100)), Poll::Wait(ms(800)));
        assert_eq!(s.poll(t0 + ms(2_900)), Poll::Settled);
        let mut fetch = Settle::new(t0);
        fetch.expect_change(t0);
        fetch.request_started("1", t0);
        assert!(
            matches!(fetch.poll(t0 + ms(500)), Poll::Wait(_)),
            "a fetch counts"
        );
    }

    #[test]
    fn after_a_load_the_quiet_window_is_short() {
        let t0 = Instant::now();
        let mut s = Settle::new(t0);
        s.after_load();
        assert_eq!(s.poll(t0 + ms(20)), Poll::Wait(ms(30)));
        assert_eq!(s.poll(t0 + LOAD_QUIET), Poll::Settled);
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
