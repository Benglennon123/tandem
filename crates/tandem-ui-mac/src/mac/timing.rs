//! Timing for the chrome's hot paths, so the human can measure with logs.
//!
//! A [`Timed`] guard logs how long its work took when it drops, at debug level
//! under the `tandem::perf` target. Turn it on with
//! `RUST_LOG=tandem::perf=debug`. Work over one 60 Hz frame logs at info, so a
//! slow frame shows up in normal logs too.

use std::time::{Duration, Instant};

/// One frame at 60 Hz. Work longer than this can drop a frame.
const FRAME: Duration = Duration::from_micros(16_667);

/// Logs the time from [`Timed::start`] to drop.
#[must_use = "the guard measures until it drops"]
pub(crate) struct Timed {
    what: &'static str,
    span: tracing::span::EnteredSpan,
    start: Instant,
}

impl Timed {
    /// Starts timing `what`, inside a span of the same name.
    pub(crate) fn start(what: &'static str) -> Self {
        Self {
            what,
            span: tracing::debug_span!(target: "tandem::perf", "timed", what).entered(),
            start: Instant::now(),
        }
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
