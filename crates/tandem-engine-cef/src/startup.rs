//! Timing for each step of starting Chromium, under the `tandem::perf` target.
//!
//! Each step logs once at debug with `what` and `elapsed_us`, the step's own
//! length. The app's launch timing measures from process start. These say where
//! that time goes inside [`crate::runtime::run_browser`]. See docs/performance.md.

use std::cell::Cell;
use std::time::{Duration, Instant};

thread_local! {
    /// When `initialize` was called. Its ready hook runs on the same thread.
    static INITIALIZE: Cell<Option<Instant>> = const { Cell::new(None) };
    /// When the ready hook returned, so the rest of `initialize` can be timed.
    static READY_DONE: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn us(d: Duration) -> u64 {
    u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
}

/// Logs that `what` took `took`.
pub(crate) fn log(what: &'static str, took: Duration) {
    let elapsed_us = us(took);
    tracing::debug!(target: "tandem::perf", what, elapsed_us, "timed");
}

/// Runs `f` and logs how long it took as `what`.
pub(crate) fn timed<R>(what: &'static str, f: impl FnOnce() -> R) -> R {
    let began = Instant::now();
    let out = f();
    log(what, began.elapsed());
    out
}

/// `initialize` is about to be called.
pub(crate) fn initialize_began() {
    INITIALIZE.with(|i| i.set(Some(Instant::now())));
}

/// Whether `initialize` was called, so Chromium runs or is starting. Call on the main
/// thread.
#[cfg(target_os = "macos")]
pub(crate) fn chromium_started() -> bool {
    INITIALIZE.with(Cell::get).is_some()
}

/// The ready hook is about to run, inside `initialize`.
pub(crate) fn ready_began() {
    if let Some(began) = INITIALIZE.with(Cell::get) {
        log("cef initialize to ready", began.elapsed());
    }
}

/// The ready hook returned after `took`.
pub(crate) fn ready_done(took: Duration) {
    log("cef ready hook", took);
    READY_DONE.with(|r| r.set(Some(Instant::now())));
}

/// `initialize` returned. Logs the part after the ready hook, then the wait
/// from here to the message loop running its first task.
pub(crate) fn initialize_done() {
    if let Some(done) = READY_DONE.with(Cell::get) {
        log("cef initialize after ready", done.elapsed());
    }
    #[cfg(target_os = "macos")]
    {
        let returned = Instant::now();
        let posted =
            crate::embed::post_to_ui(move || log("cef loop first task", returned.elapsed()));
        if !posted {
            tracing::debug!(target: "tandem::perf", "first loop task not posted");
        }
    }
}
