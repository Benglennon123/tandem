//! The one place every measurement goes, from any thread.
//!
//! Recording is a lock of an uncontended mutex and a few additions, cheap enough for
//! every input event. The shell calls [`take`] now and then and writes what it got.
//!
//! Three small pieces of main thread context live here too, so crates that time
//! things need not depend on each other:
//!
//! - The input being dispatched: the engine's `sendEvent:` sets its timestamp with
//!   [`with_input`], and the chrome reads it with [`input_at`] to time an action
//!   from the input that asked for it.
//! - What is running: [`activity`] names the handler or action under way, so a
//!   hang says what the main thread was doing.
//! - Whether tandem is in front: the chrome sets it with [`set_shown`] as the app
//!   becomes active or not and its windows show or hide, so a hang says whether
//!   the human could have felt it.

use std::cell::Cell;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::kind::{Action, Input, Shown};
use crate::load::PageLoad;
use crate::served::Served;
use crate::tally::{Hang, PageView, Tally};

static TALLY: Mutex<Option<Tally>> = Mutex::new(None);
static ACTIVITY: Mutex<Option<&'static str>> = Mutex::new(None);
/// The [`Shown`] state, as its index. A lock-free read, so the hang watcher can
/// read it while the main thread is stuck.
static SHOWN: AtomicU8 = AtomicU8::new(Shown::Unknown.index());

thread_local! {
    /// The timestamp of the input being dispatched, in seconds since boot.
    static INPUT_AT: Cell<Option<f64>> = const { Cell::new(None) };
}

fn tally() -> MutexGuard<'static, Option<Tally>> {
    TALLY.lock().unwrap_or_else(PoisonError::into_inner)
}

fn with_tally(f: impl FnOnce(&mut Tally)) {
    let mut guard = tally();
    let t = guard.get_or_insert_with(|| Tally::starting(now_secs(), std::process::id()));
    f(t);
}

/// Seconds since the Unix epoch.
#[must_use]
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Counts one input event.
pub fn record_input(kind: Input, lag: Duration, dispatch: Duration) {
    with_tally(|t| t.input(kind, lag, dispatch));
}

/// Counts one chrome action, `None` when it showed no frame.
pub fn record_action(action: Action, to_frame: Option<Duration>) {
    with_tally(|t| t.action(action, to_frame));
}

/// Counts one main thread hang.
pub fn record_hang(hang: Hang) {
    with_tally(|t| t.hang(hang));
}

/// Counts one page view on `site`, a registrable domain.
pub fn record_page(site: &str, view: &PageView) {
    with_tally(|t| t.page(site, view));
}

/// Counts one page load on `site`, a registrable domain.
pub fn record_load(site: &str, load: &PageLoad) {
    with_tally(|t| t.load(site, load));
}

/// Counts one page the human waited on, served by `served`, with the wait if known.
pub fn record_served(served: Served, wait: Option<Duration>) {
    with_tally(|t| t.served(served, wait));
}

/// Everything since the last call, ended now, and starts a new tally.
#[must_use]
pub fn take() -> Tally {
    let now = now_secs();
    let fresh = Tally::starting(now, std::process::id());
    let mut taken = tally()
        .replace(fresh)
        .unwrap_or_else(|| Tally::starting(now, std::process::id()));
    taken.to = now;
    taken
}

/// Runs `f` with `at` as the input being dispatched, in seconds since boot as
/// `NSEvent` stamps it. Main thread only.
pub fn with_input<R>(at: f64, f: impl FnOnce() -> R) -> R {
    let previous = INPUT_AT.with(|i| i.replace(Some(at)));
    let out = f();
    INPUT_AT.with(|i| i.set(previous));
    out
}

/// The timestamp of the input being dispatched on this thread, if any.
#[must_use]
pub fn input_at() -> Option<f64> {
    INPUT_AT.with(Cell::get)
}

/// Names what the main thread is doing until the guard drops.
#[must_use = "the activity lasts until the guard drops"]
pub fn activity(what: &'static str) -> Activity {
    let previous = ACTIVITY
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .replace(what);
    Activity { previous }
}

/// What the main thread is doing now, if anything named it.
#[must_use]
pub fn current_activity() -> Option<&'static str> {
    *ACTIVITY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Notes whether tandem is in front now. Called by the chrome when that changes.
pub fn set_shown(shown: Shown) {
    SHOWN.store(shown.index(), Ordering::Relaxed);
}

/// Whether tandem is in front now, as last set.
#[must_use]
pub fn shown() -> Shown {
    Shown::from_index(SHOWN.load(Ordering::Relaxed))
}

/// Restores the activity before it when dropped.
pub struct Activity {
    previous: Option<&'static str>,
}

impl Drop for Activity {
    fn drop(&mut self) {
        *ACTIVITY.lock().unwrap_or_else(PoisonError::into_inner) = self.previous;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activities_nest_and_restore() {
        let outer = activity("input key");
        assert_eq!(current_activity(), Some("input key"));
        {
            let _inner = activity("tab switch");
            assert_eq!(current_activity(), Some("tab switch"));
        }
        assert_eq!(current_activity(), Some("input key"));
        drop(outer);
        assert_eq!(current_activity(), None);
    }

    #[test]
    fn shown_reads_what_was_set_last() {
        set_shown(Shown::Front);
        assert_eq!(shown(), Shown::Front);
        set_shown(Shown::Hidden);
        assert_eq!(shown(), Shown::Hidden);
    }

    #[test]
    fn the_input_clock_is_set_only_during_dispatch() {
        assert_eq!(input_at(), None);
        let seen = with_input(12.5, input_at);
        assert_eq!(seen, Some(12.5));
        assert_eq!(input_at(), None);
    }

    #[test]
    fn take_hands_over_what_was_recorded() {
        record_action(Action::CloseTab, Some(Duration::from_millis(12)));
        let taken = take();
        assert!(taken.actions.contains_key(&Action::CloseTab));
        assert!(!take().actions.contains_key(&Action::CloseTab));
    }
}
