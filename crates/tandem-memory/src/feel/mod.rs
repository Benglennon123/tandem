//! What tandem's memory savings cost the human in feel.
//!
//! People do not notice megabytes. They notice a tab loading again when they come
//! back to it, going back and waiting for a page, and the Mac slowing down. tandem
//! unloads hidden tabs and keeps a small back/forward cache to save memory, so this
//! counts what each saving cost:
//!
//! - [`Returns`] follows each unloaded tab until the human comes back and its page
//!   has loaded again.
//! - [`Note`]s record each unload with what it freed, each return with its wait,
//!   and each back or forward step with whether the cache served it. The memory
//!   logger keeps them in the history files next to the samples, so
//!   `just mem-history` can put memory saved next to reloads caused.
//! - [`Totals`] sums the same up for the anonymous `tab_reloads` event.
//!
//! No URL, title or path is kept.

pub mod relief;
pub mod returns;
pub mod summary;

use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

pub use relief::Relief;
pub use returns::{Return, Returns, Shown};

use crate::Pressure;
use crate::system::System;

/// Why a tab unloaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reason {
    /// Off screen past the unload time, 10 minutes by default.
    Idle,
    /// Among the largest hidden tabs while macOS reported memory pressure.
    Pressure,
    /// The human was away from tandem long enough for the page in front to unload.
    Away,
}

impl Reason {
    /// How many reasons there are, the length of a per-reason array.
    pub const COUNT: usize = 3;

    /// Every reason, in the order reports show them.
    pub const ALL: [Reason; Reason::COUNT] = [Reason::Idle, Reason::Pressure, Reason::Away];

    /// The reason's slot in a per-reason array.
    #[must_use]
    pub fn index(self) -> usize {
        match self {
            Reason::Idle => 0,
            Reason::Pressure => 1,
            Reason::Away => 2,
        }
    }

    /// The word reports use.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Reason::Idle => "idle",
            Reason::Pressure => "pressure",
            Reason::Away => "away",
        }
    }
}

/// One thing that happened, as kept in the history files. Times are seconds since
/// the epoch, durations whole milliseconds or seconds. `pid` is the browser's root
/// process, as in a sample.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Note {
    /// Tabs unloaded for one reason in one check, and the memory of the renderers
    /// that exited in the seconds after. A check that unloaded for both reasons
    /// splits it between them by tab count.
    Unload {
        /// When.
        at: u64,
        /// The browser.
        pid: i32,
        /// Why.
        reason: Reason,
        /// How many tabs.
        tabs: u64,
        /// Megabytes the exited renderers held. GPU memory is left out.
        freed_mb: i64,
    },
    /// The human came back to an unloaded tab and its page loaded again.
    Return {
        /// When it finished loading.
        at: u64,
        /// The browser.
        pid: i32,
        /// Why the tab had unloaded.
        reason: Reason,
        /// Seconds the tab was off screen.
        away_s: u64,
        /// Seconds of that it was unloaded.
        unloaded_s: u64,
        /// Milliseconds until the page committed, if it did.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        commit_ms: Option<u64>,
        /// Milliseconds until the load ended.
        done_ms: u64,
    },
    /// A back or forward step.
    Step {
        /// When it finished.
        at: u64,
        /// The browser.
        pid: i32,
        /// The back/forward cache served it, so it showed at once.
        cached: bool,
        /// Milliseconds until the page committed.
        commit_ms: u64,
        /// Milliseconds until the load ended.
        done_ms: u64,
    },
    /// tandem asked Chromium to free its caches, and what the browser process and
    /// the whole tree measured just before and a few seconds after.
    Relief {
        /// When it was sent.
        at: u64,
        /// The browser.
        pid: i32,
        /// In front while the human was idle, or in the background.
        relief: Relief,
        /// Megabytes the browser process held just before.
        browser_before_mb: u64,
        /// Megabytes the browser process held a few seconds after.
        browser_after_mb: u64,
        /// Megabytes the whole tree held just before.
        total_before_mb: u64,
        /// Megabytes the whole tree held a few seconds after.
        total_after_mb: u64,
    },
}

impl Note {
    /// When it happened.
    #[must_use]
    pub fn at(&self) -> u64 {
        match self {
            Note::Unload { at, .. }
            | Note::Return { at, .. }
            | Note::Step { at, .. }
            | Note::Relief { at, .. } => *at,
        }
    }

    /// The note for a return that finished at `at`.
    #[must_use]
    pub fn of_return(back: &Return, at: u64, pid: i32) -> Note {
        Note::Return {
            at,
            pid,
            reason: back.reason,
            away_s: back.away.as_secs(),
            unloaded_s: back.unloaded.as_secs(),
            commit_ms: back.commit.map(whole_ms),
            done_ms: whole_ms(back.done),
        }
    }
}

/// Whole milliseconds of a duration.
#[must_use]
pub fn whole_ms(d: std::time::Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// Notes waiting for the logger to keep them. Capped, in case history is off.
const QUEUE: usize = 512;

/// Waits kept for the percentiles between two reports. Counts count all.
const KEEP: usize = 2000;

static PENDING: Mutex<Vec<Note>> = Mutex::new(Vec::new());
static TOTALS: Mutex<Totals> = Mutex::new(Totals::new());

/// Records a note: the logger keeps it with the next sample, and it counts toward
/// the [`Totals`].
pub fn note(note: Note) {
    TOTALS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .add(&note);
    let mut pending = PENDING.lock().unwrap_or_else(PoisonError::into_inner);
    if pending.len() < QUEUE {
        pending.push(note);
    }
}

/// Counts a tab switch toward the [`Totals`].
pub fn switched() {
    TOTALS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .switches += 1;
}

/// Counts one minute of the Mac's memory toward the [`Totals`].
pub fn minute(system: &System) {
    TOTALS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .minute(system);
}

/// The notes recorded since the last call.
pub(crate) fn take_pending() -> Vec<Note> {
    std::mem::take(&mut *PENDING.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The totals since the last call, which starts new ones.
#[must_use]
pub fn take_totals() -> Totals {
    let mut totals = TOTALS.lock().unwrap_or_else(PoisonError::into_inner);
    let last = totals.last_system;
    let taken = std::mem::take(&mut *totals);
    totals.last_system = last;
    taken
}

/// What memory savings cost since the last report, summed up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Totals {
    /// Tabs unloaded, by [`Reason::index`].
    pub unloads: [u64; Reason::COUNT],
    /// Megabytes those unloads freed, by reason.
    pub freed_mb: [i64; Reason::COUNT],
    /// Returns to unloaded tabs, by reason.
    pub returns: [u64; Reason::COUNT],
    /// Each return's wait until the load ended, in milliseconds.
    pub return_ms: Vec<u64>,
    /// Tab switches to a tab shown before.
    pub switches: u64,
    /// Back and forward steps.
    pub steps: u64,
    /// Steps the cache missed.
    pub step_misses: u64,
    /// Each step the cache missed, its wait until the load ended in milliseconds.
    pub step_miss_ms: Vec<u64>,
    /// Minutes the Mac reported warning pressure.
    pub warn_minutes: u64,
    /// Minutes the Mac reported critical pressure.
    pub critical_minutes: u64,
    /// Megabytes the Mac swapped out.
    pub swapped_out_mb: u64,
    last_system: Option<System>,
}

impl Default for Totals {
    fn default() -> Self {
        Self::new()
    }
}

impl Totals {
    const fn new() -> Self {
        Self {
            unloads: [0; Reason::COUNT],
            freed_mb: [0; Reason::COUNT],
            returns: [0; Reason::COUNT],
            return_ms: Vec::new(),
            switches: 0,
            steps: 0,
            step_misses: 0,
            step_miss_ms: Vec::new(),
            warn_minutes: 0,
            critical_minutes: 0,
            swapped_out_mb: 0,
            last_system: None,
        }
    }

    fn add(&mut self, note: &Note) {
        match *note {
            Note::Unload {
                reason,
                tabs,
                freed_mb,
                ..
            } => {
                self.unloads[reason.index()] += tabs;
                self.freed_mb[reason.index()] += freed_mb;
            }
            Note::Return {
                reason, done_ms, ..
            } => {
                self.returns[reason.index()] += 1;
                if self.return_ms.len() < KEEP {
                    self.return_ms.push(done_ms);
                }
            }
            Note::Step {
                cached, done_ms, ..
            } => {
                self.steps += 1;
                if !cached {
                    self.step_misses += 1;
                    if self.step_miss_ms.len() < KEEP {
                        self.step_miss_ms.push(done_ms);
                    }
                }
            }
            Note::Relief { .. } => {}
        }
    }

    fn minute(&mut self, system: &System) {
        match system.pressure {
            Pressure::Normal => {}
            Pressure::Warn => self.warn_minutes += 1,
            Pressure::Critical => self.critical_minutes += 1,
        }
        if let Some(last) = &self.last_system {
            self.swapped_out_mb += system.swapped_out_mb_since(last);
        }
        self.last_system = Some(*system);
    }

    /// True when nothing worth sending happened.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.unloads == [0; Reason::COUNT]
            && self.returns == [0; Reason::COUNT]
            && self.steps == 0
            && self.switches == 0
            && self.warn_minutes == 0
            && self.critical_minutes == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_round_trip_as_tagged_lines() -> Result<(), serde_json::Error> {
        let note = Note::Return {
            at: 5,
            pid: 9,
            reason: Reason::Pressure,
            away_s: 120,
            unloaded_s: 60,
            commit_ms: Some(240),
            done_ms: 900,
        };
        let line = serde_json::to_string(&note)?;
        assert!(line.starts_with(r#"{"kind":"return""#), "{line}");
        assert!(line.contains(r#""reason":"pressure""#), "{line}");
        assert_eq!(serde_json::from_str::<Note>(&line)?, note);
        Ok(())
    }

    #[test]
    fn totals_sum_by_reason_and_count_pressure_minutes() {
        let mut t = Totals::new();
        t.add(&Note::Unload {
            at: 0,
            pid: 1,
            reason: Reason::Idle,
            tabs: 3,
            freed_mb: 300,
        });
        t.add(&Note::Unload {
            at: 0,
            pid: 1,
            reason: Reason::Pressure,
            tabs: 1,
            freed_mb: 150,
        });
        t.add(&Note::Step {
            at: 0,
            pid: 1,
            cached: true,
            commit_ms: 5,
            done_ms: 5,
        });
        t.add(&Note::Step {
            at: 0,
            pid: 1,
            cached: false,
            commit_ms: 200,
            done_ms: 700,
        });
        assert_eq!(t.unloads, [3, 1, 0]);
        assert_eq!(t.freed_mb, [300, 150, 0]);
        assert_eq!((t.steps, t.step_miss_ms.clone()), (2, vec![700]));

        let page = 16 << 10;
        let calm = System {
            swapouts: 0,
            page_bytes: page,
            ..System::default()
        };
        let short = System {
            pressure: Pressure::Warn,
            swapouts: 6400,
            ..calm
        };
        t.minute(&calm);
        t.minute(&short);
        assert_eq!((t.warn_minutes, t.swapped_out_mb), (1, 100));
        assert!(!t.is_empty());
        assert!(Totals::new().is_empty());
    }
}
