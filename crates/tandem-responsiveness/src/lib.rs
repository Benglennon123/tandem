//! How responsive tandem feels, measured while it runs.
//!
//! Five things are timed, each by the crate that sees it:
//!
//! - Input lag: every click, key, scroll and gesture, from the moment macOS stamped
//!   it to dispatch, and how long dispatch took. The engine's `sendEvent:` records it.
//! - Chrome actions: from the input that asked for a tab switch, the command bar, a
//!   new or closed tab, a split or the sidebar, to the frame that shows the result.
//!   The chrome records it.
//! - Main thread hangs: a watcher thread pings the main thread every 50 ms, see
//!   [`hang`]. A stuck ping gets a stack sample of the main thread, see [`stack`],
//!   and notes whether tandem was in front.
//! - Page interactions: Chromium's Event Timing and long animation frames for each
//!   page, kept by registrable domain only, never a URL.
//! - Page loads: where each document's load time went, from its Navigation Timing
//!   and paint timing, by registrable domain too. See [`load`]. And how each page
//!   the human waited on was served: loaded ahead, prerendered, from a cache, or
//!   over the network. See [`served`].
//!
//! Everything goes to one [`recorder`] as plain numbers. The shell takes a
//! [`Tally`] from it now and then, appends it to a file per day ([`daily`]), and
//! `just responsiveness` sums the files up with [`report`]. Plain data and one
//! watcher thread. No AppKit, no CEF. The one unsafe module, [`sampler`], reads
//! the main thread's stack through Mach calls.

pub mod daily;
pub mod hang;
pub mod histogram;
pub mod inp;
pub mod kind;
pub mod load;
pub mod recorder;
pub mod report;
// Suspends a thread and reads its registers and stack through Mach calls.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub mod sampler;
pub mod served;
pub mod stack;
pub mod tally;

use std::time::Duration;

pub use histogram::Histogram;
pub use kind::{Action, Input, Shown};
pub use load::{LoadKind, PageLoad, Phase};
pub use served::{Served, ServedTally};
pub use stack::{Frame, Place};
pub use tally::{Hang, PageView, Tally};

/// One frame at 120 Hz. An input that waits or takes longer can cost a frame.
pub const SLOW_INPUT: Duration = Duration::from_micros(8_333);

/// An interaction this fast feels instant. The report's headline is the share of
/// interactions under it.
pub const INSTANT: Duration = Duration::from_millis(50);

/// The budget from an input to the frame that shows a chrome action.
pub const ACTION_BUDGET: Duration = Duration::from_millis(50);

/// The budget for a page's interaction to next paint, as web.dev rates good.
pub const INP_BUDGET: Duration = Duration::from_millis(200);

/// A main thread stall longer than this is a hang.
pub const HANG: Duration = Duration::from_millis(100);

/// No hang should last longer than this.
pub const HANG_BUDGET: Duration = Duration::from_millis(250);

/// What can go wrong reading or writing responsiveness files.
#[derive(Debug, thiserror::Error)]
pub enum ResponsivenessError {
    /// A file could not be read or written.
    #[error("responsiveness file: {0}")]
    Io(#[from] std::io::Error),
    /// A tally could not be written as JSON.
    #[error("responsiveness json: {0}")]
    Json(#[from] serde_json::Error),
}

/// Microseconds in `d`, saturating.
#[must_use]
pub fn micros(d: Duration) -> u64 {
    u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
}
