//! Timing for the chrome's hot paths, so the human can measure with logs.
//!
//! A [`Timed`] guard logs how long its work took when it drops, at debug level
//! under the `tandem::perf` target. Turn it on with
//! `RUST_LOG=tandem::perf=debug`. Work over one 60 Hz frame logs at info, so a
//! slow frame shows up in normal logs too. While it runs, its name is the main
//! thread's activity, so a hang says which work was under way.

use std::time::{Duration, Instant};

/// One frame at 60 Hz. Work longer than this can drop a frame.
const FRAME: Duration = Duration::from_micros(16_667);

/// Logs the time from [`Timed::start`] to drop.
#[must_use = "the guard measures until it drops"]
pub(crate) struct Timed {
    what: &'static str,
    /// Names the work for the hang watcher while it runs.
    _activity: tandem_responsiveness::recorder::Activity,
    span: tracing::span::EnteredSpan,
    start: Instant,
}

impl Timed {
    /// Starts timing `what`, inside a span of the same name.
    pub(crate) fn start(what: &'static str) -> Self {
        Self {
            what,
            _activity: tandem_responsiveness::recorder::activity(what),
            span: tracing::debug_span!(target: "tandem::perf", "timed", what).entered(),
            start: Instant::now(),
        }
    }
}

impl Timed {
    /// Runs `f` and logs its length at debug, never as a slow frame. For parts of
    /// work that a [`Timed`] guard already covers, so one slow frame logs once.
    pub(crate) fn quiet<R>(what: &'static str, f: impl FnOnce() -> R) -> R {
        let start = Instant::now();
        let out = f();
        // Microseconds fit in u64 for any real duration.
        #[allow(clippy::cast_possible_truncation)]
        let elapsed_us = start.elapsed().as_micros() as u64;
        tracing::debug!(target: "tandem::perf", what, elapsed_us, "timed");
        out
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        let elapsed = self.start.elapsed();
        // Microseconds fit in u64 for any real duration.
        #[allow(clippy::cast_possible_truncation)]
        let elapsed_us = elapsed.as_micros() as u64;
        let what = self.what;
        if elapsed > FRAME {
            tracing::info!(target: "tandem::perf", what, elapsed_us, "slow frame");
        } else {
            tracing::debug!(target: "tandem::perf", what, elapsed_us, "timed");
        }
        let _ = &self.span;
    }
}
