//! Times every input event `sendEvent:` dispatches: clicks, keys, scrolls and
//! gestures.
//!
//! For each event, lag is from the moment macOS stamped it to dispatch starting,
//! and dispatch is how long the app took with it, Chromium's handler included. Both
//! go to `tandem_responsiveness`. Logs under the `tandem::perf` target: one line per
//! click, key or gesture at debug, one `scroll` line per scroll gesture at debug, and
//! a `slow input event` line at info for any event over one 120 Hz frame.
//!
//! While an event is dispatched, its timestamp is the current input, so a chrome
//! action it starts is timed from it, and its kind names the main thread's activity
//! for the hang watcher.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use objc2_app_kit::{NSEvent, NSEventPhase, NSEventType};
use objc2_foundation::NSProcessInfo;
use tandem_responsiveness::{Input, SLOW_INPUT, micros, recorder};

use crate::scroll_timing::{ScrollSummary, ScrollTiming};

thread_local! {
    /// Totals for the scroll gesture in progress. Main thread only.
    static SCROLL: RefCell<ScrollTiming> = RefCell::new(ScrollTiming::default());
}

/// The kind of input `event` is, or None for moves, drags and system events,
/// which are not timed.
fn kind(event: &NSEvent) -> Option<Input> {
    let t = event.r#type();
    if t == NSEventType::ScrollWheel {
        Some(Input::Scroll)
    } else if [
        NSEventType::LeftMouseDown,
        NSEventType::LeftMouseUp,
        NSEventType::RightMouseDown,
        NSEventType::RightMouseUp,
        NSEventType::OtherMouseDown,
        NSEventType::OtherMouseUp,
    ]
    .contains(&t)
    {
        Some(Input::Click)
    } else if [
        NSEventType::KeyDown,
        NSEventType::KeyUp,
        NSEventType::FlagsChanged,
    ]
    .contains(&t)
    {
        Some(Input::Key)
    } else if [
        NSEventType::Magnify,
        NSEventType::Rotate,
        NSEventType::Swipe,
        NSEventType::SmartMagnify,
    ]
    .contains(&t)
    {
        Some(Input::Gesture)
    } else {
        None
    }
}

/// The main thread's activity while an event of `kind` dispatches.
fn activity_name(kind: Input) -> &'static str {
    match kind {
        Input::Click => "input click",
        Input::Key => "input key",
        Input::Scroll => "input scroll",
        Input::Gesture => "input gesture",
    }
}

/// Dispatches `event` with `dispatch`, timing it if it is an input.
pub(crate) fn dispatch(event: &NSEvent, dispatch: impl FnOnce()) {
    let Some(kind) = kind(event) else {
        dispatch();
        return;
    };
    let stamped = event.timestamp();
    let now = NSProcessInfo::processInfo().systemUptime();
    let lag = Duration::try_from_secs_f64(now - stamped).unwrap_or_default();
    let start = Instant::now();
    {
        let _activity = recorder::activity(activity_name(kind));
        recorder::with_input(stamped, dispatch);
    }
    let took = start.elapsed();
    recorder::record_input(kind, lag, took);
    if lag > SLOW_INPUT || took > SLOW_INPUT {
        tracing::info!(
            target: "tandem::perf",
            kind = kind.name(),
            lag_us = micros(lag),
            dispatch_us = micros(took),
            "slow input event"
        );
    }
    if kind == Input::Scroll {
        scrolled(event, stamped, lag, took);
    } else {
        tracing::debug!(
            target: "tandem::perf",
            what = "input",
            kind = kind.name(),
            lag_us = micros(lag),
            dispatch_us = micros(took),
            "timed"
        );
    }
}

/// Adds a scroll event to its gesture, logging each gesture as it closes.
fn scrolled(event: &NSEvent, stamped: f64, lag: Duration, took: Duration) {
    // Momentum ending closes a trackpad gesture. Anything else, such as a mouse
    // wheel or a lift with no flick, closes on the next scroll after a pause.
    let momentum = event.momentumPhase();
    let finished =
        momentum.contains(NSEventPhase::Ended) || momentum.contains(NSEventPhase::Cancelled);
    let at = Duration::try_from_secs_f64(stamped).unwrap_or_default();
    SCROLL.with(|t| {
        let mut t = t.borrow_mut();
        if let Some(previous) = t.record(at, lag, took) {
            log(previous);
        }
        if finished && let Some(summary) = t.finish() {
            log(summary);
        }
    });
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
