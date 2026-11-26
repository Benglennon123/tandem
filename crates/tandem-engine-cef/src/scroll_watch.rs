//! Feeds scroll events from `sendEvent:` into [`ScrollTiming`] and logs each gesture.
//!
//! Logs under the `tandem::perf` target: one `scroll` line per gesture at debug, and
//! a `slow scroll event` line at info for any single event over one 120 Hz frame.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use objc2_app_kit::{NSEvent, NSEventPhase, NSEventType};
use objc2_foundation::NSProcessInfo;

use crate::scroll_timing::{SLOW_EVENT, ScrollSummary, ScrollTiming};

thread_local! {
    /// Totals for the gesture in progress. Main thread only.
    static TIMING: RefCell<ScrollTiming> = RefCell::new(ScrollTiming::default());
}

/// A scroll event being dispatched.
pub(crate) struct ScrollEvent {
    start: Instant,
    at: Duration,
    lag: Duration,
}

/// Starts timing `event` if it is a scroll. Call just before dispatching it.
pub(crate) fn start(event: &NSEvent) -> Option<ScrollEvent> {
    if event.r#type() != NSEventType::ScrollWheel {
        return None;
    }
    let stamped = event.timestamp();
    let now = NSProcessInfo::processInfo().systemUptime();
    Some(ScrollEvent {
        start: Instant::now(),
        at: Duration::try_from_secs_f64(stamped).unwrap_or_default(),
        lag: Duration::try_from_secs_f64(now - stamped).unwrap_or_default(),
    })
}

impl ScrollEvent {
    /// Records the event once it has been dispatched.
    pub(crate) fn done(self, event: &NSEvent) {
        let dispatch = self.start.elapsed();
        if self.lag > SLOW_EVENT || dispatch > SLOW_EVENT {
            tracing::info!(
                target: "tandem::perf",
                lag_us = micros(self.lag),
                dispatch_us = micros(dispatch),
                "slow scroll event"
            );
        }
        // Momentum ending closes a trackpad gesture. Anything else, such as a mouse
        // wheel or a lift with no flick, closes on the next scroll after a pause.
        let momentum = event.momentumPhase();
        let finished =
            momentum.contains(NSEventPhase::Ended) || momentum.contains(NSEventPhase::Cancelled);
        TIMING.with(|t| {
            let mut t = t.borrow_mut();
            if let Some(previous) = t.record(self.at, self.lag, dispatch) {
                log(previous);
            }
            if finished && let Some(summary) = t.finish() {
                log(summary);
            }
        });
    }
}

fn micros(d: Duration) -> u64 {
    u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
}

fn log(s: ScrollSummary) {
    tracing::debug!(
        target: "tandem::perf",
        what = "scroll",
        events = s.events,
        lag_avg_us = s.lag_avg_us,
        lag_max_us = s.lag_max_us,
        dispatch_max_us = s.dispatch_max_us,
        slow = s.slow,
        "timed"
    );
}
