//! Timing for scroll events on the main thread, so scroll stutter can be measured.
//!
//! Every scroll event the app receives passes through the browser process's main
//! thread on its way to Chromium. If that thread is busy, events wait, and the page
//! moves in jumps. [`ScrollTiming`] records two numbers for each event:
//!
//! - lag: from the moment macOS stamped the event to the moment the app began to
//!   dispatch it. High lag means the main thread was busy with something else.
//! - dispatch: how long dispatching it took, including Chromium's own handler.
//!
//! It sums them per gesture, so the logs show one line per scroll rather than one
//! per event.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use std::time::Duration;

/// One frame at 120 Hz, as on a ProMotion display. An event that waits or takes
/// longer than this can cost a frame.
pub(crate) const SLOW_EVENT: Duration = tandem_responsiveness::SLOW_INPUT;

/// A pause this long between events starts a new gesture. Mouse wheels have no
/// phases, so this is how their gestures end.
pub(crate) const GESTURE_GAP: Duration = Duration::from_millis(300);

/// What one scroll gesture cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScrollSummary {
    /// Scroll events in the gesture.
    pub events: u32,
    /// Mean lag, in microseconds.
    pub lag_avg_us: u64,
    /// Worst lag, in microseconds.
    pub lag_max_us: u64,
    /// Worst dispatch time, in microseconds.
    pub dispatch_max_us: u64,
    /// Events whose lag or dispatch passed [`SLOW_EVENT`].
    pub slow: u32,
}

/// Running totals for the current gesture.
#[derive(Debug, Default)]
pub(crate) struct ScrollTiming {
    events: u32,
    lag_total_us: u64,
    lag_max_us: u64,
    dispatch_max_us: u64,
    slow: u32,
    last: Option<Duration>,
}

fn micros(d: Duration) -> u64 {
    u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
}

impl ScrollTiming {
    /// Records one event stamped at `at`, time since boot as macOS gives it.
    ///
    /// Returns the previous gesture's summary if this event starts a new one after
    /// a pause of [`GESTURE_GAP`].
    pub(crate) fn record(
        &mut self,
        at: Duration,
        lag: Duration,
        dispatch: Duration,
    ) -> Option<ScrollSummary> {
        let previous = match self.last {
            Some(last) if at.saturating_sub(last) >= GESTURE_GAP => self.finish(),
            _ => None,
        };
        self.last = Some(at);
        self.events += 1;
        self.lag_total_us += micros(lag);
        self.lag_max_us = self.lag_max_us.max(micros(lag));
        self.dispatch_max_us = self.dispatch_max_us.max(micros(dispatch));
        if lag > SLOW_EVENT || dispatch > SLOW_EVENT {
            self.slow += 1;
        }
        previous
    }

    /// Ends the gesture, as when the fingers lift or momentum stops, and returns
    /// what it cost. `None` if no event was recorded.
    pub(crate) fn finish(&mut self) -> Option<ScrollSummary> {
        if self.events == 0 {
            return None;
        }
        let summary = ScrollSummary {
            events: self.events,
            lag_avg_us: self.lag_total_us / u64::from(self.events),
            lag_max_us: self.lag_max_us,
            dispatch_max_us: self.dispatch_max_us,
            slow: self.slow,
        };
        *self = Self::default();
        Some(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn sums_one_gesture() {
        let mut t = ScrollTiming::default();
        assert_eq!(t.record(MS * 1000, MS, MS * 2), None);
        assert_eq!(t.record(MS * 1008, MS * 3, MS), None);
        assert_eq!(t.record(MS * 1016, MS * 20, MS), None);
        let s = t.finish();
        assert_eq!(
            s,
            Some(ScrollSummary {
                events: 3,
                lag_avg_us: 8_000,
                lag_max_us: 20_000,
                dispatch_max_us: 2_000,
                slow: 1,
            })
        );
        assert_eq!(t.finish(), None);
    }

    #[test]
    fn a_pause_starts_a_new_gesture() {
        let mut t = ScrollTiming::default();
        t.record(MS * 1000, MS, MS);
        t.record(MS * 1010, MS, MS);
        let previous = t.record(MS * 2000, MS * 2, MS);
        assert_eq!(previous.map(|s| s.events), Some(2));
        assert_eq!(t.finish().map(|s| s.events), Some(1));
    }

    #[test]
    fn slow_dispatch_counts() {
        let mut t = ScrollTiming::default();
        t.record(MS, Duration::ZERO, MS * 9);
        assert_eq!(t.finish().map(|s| s.slow), Some(1));
    }
}
