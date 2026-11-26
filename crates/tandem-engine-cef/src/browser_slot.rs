//! The slot an embedded page's browser lands in once Chromium has made it.
//!
//! `embed::EmbeddedBrowser::create_in` asks CEF for a browser and returns at once.
//! CEF makes the browser later on the UI thread and hands it to `on_after_created`,
//! which puts it here. Work the app asks for in between waits in the slot, in order,
//! and runs as soon as the browser arrives. If the app lets go of the page first, the
//! browser is closed the moment it arrives.
//!
//! The slot is generic and outside `embed`, so its rules are tested without CEF.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Work that waits for the browser.
type Job<T> = Box<dyn FnOnce(&T) + Send>;

/// Where a page's browser is in its life.
enum State<T> {
    /// Asked for. Jobs wait until it arrives.
    Pending(Vec<Job<T>>),
    /// Created and running.
    Live(T),
    /// The app let go of the page before the browser arrived.
    Abandoned,
    /// Closed, or never arriving.
    Gone,
}

/// What to do with a browser that just arrived.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Arrival {
    /// It is the page's browser now. Waiting jobs have run.
    Kept,
    /// The page was let go while it was being made. Close it.
    Close,
    /// The page already has a browser, or is gone. Not this slot's business.
    Ignored,
}

/// One page's browser, shared by the page and its life span handler.
pub(crate) struct Slot<T>(Arc<Mutex<State<T>>>);

impl<T> Clone for Slot<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(State::Pending(Vec::new()))))
    }
}

impl<T: Clone> Slot<T> {
    fn lock(&self) -> MutexGuard<'_, State<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The browser, once it has arrived and until it is let go.
    pub(crate) fn live(&self) -> Option<T> {
        match &*self.lock() {
            State::Live(live) => Some(live.clone()),
            _ => None,
        }
    }

    /// Runs `job` on the browser now if it is live, or once it arrives.
    /// Dropped if the page is let go first.
    pub(crate) fn run(&self, job: impl FnOnce(&T) + Send + 'static) {
        let live = {
            let mut state = self.lock();
            match &mut *state {
                State::Pending(jobs) => {
                    jobs.push(Box::new(job));
                    return;
                }
                State::Live(live) => live.clone(),
                State::Abandoned | State::Gone => return,
            }
        };
        // Outside the lock, so the job may queue more work on this page.
        job(&live);
    }

    /// A browser arrived. Keeps it and runs the waiting jobs in order, or says to
    /// close it. Only the first browser counts.
    pub(crate) fn arrived(&self, browser: &T) -> Arrival {
        let jobs = {
            let mut state = self.lock();
            match &mut *state {
                State::Pending(jobs) => {
                    let jobs = std::mem::take(jobs);
                    *state = State::Live(browser.clone());
                    jobs
                }
                State::Abandoned => {
                    *state = State::Gone;
                    return Arrival::Close;
                }
                State::Live(_) | State::Gone => return Arrival::Ignored,
            }
        };
        for job in jobs {
            job(browser);
        }
        Arrival::Kept
    }

    /// The app let go of the page. Returns the browser to close if it is live.
    /// If it is still being made, it is closed when it arrives.
    pub(crate) fn abandon(&self) -> Option<T> {
        let mut state = self.lock();
        match std::mem::replace(&mut *state, State::Gone) {
            State::Pending(_) => {
                *state = State::Abandoned;
                None
            }
            State::Live(live) => Some(live),
            State::Abandoned => {
                *state = State::Abandoned;
                None
            }
            State::Gone => None,
        }
    }

    /// No browser will arrive, or it must not be kept. Waiting jobs are dropped.
    pub(crate) fn fail(&self) {
        *self.lock() = State::Gone;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(log: &Arc<Mutex<Vec<String>>>, what: &str) -> impl FnOnce(&u32) + Send + 'static {
        let log = Arc::clone(log);
        let what = what.to_owned();
        move |b: &u32| log.lock().unwrap().push(format!("{what}@{b}"))
    }

    #[test]
    fn jobs_wait_for_the_browser_and_run_in_order() {
        let slot = Slot::<u32>::default();
        let log = Arc::default();
        slot.run(record(&log, "load"));
        slot.run(record(&log, "show"));
        assert!(log.lock().unwrap().is_empty());
        assert_eq!(slot.live(), None);

        assert_eq!(slot.arrived(&7), Arrival::Kept);
        assert_eq!(*log.lock().unwrap(), ["load@7", "show@7"]);
        assert_eq!(slot.live(), Some(7));
    }

    #[test]
    fn jobs_run_at_once_on_a_live_browser() {
        let slot = Slot::<u32>::default();
        slot.arrived(&3);
        let log = Arc::default();
        slot.run(record(&log, "focus"));
        assert_eq!(*log.lock().unwrap(), ["focus@3"]);
    }

    #[test]
    fn a_job_may_queue_more_work() {
        let slot = Slot::<u32>::default();
        let log: Arc<Mutex<Vec<String>>> = Arc::default();
        let inner = slot.clone();
        let inner_log = Arc::clone(&log);
        slot.run(move |_| inner.run(record(&inner_log, "nested")));
        slot.arrived(&1);
        assert_eq!(*log.lock().unwrap(), ["nested@1"]);
    }

    #[test]
    fn a_page_let_go_early_closes_its_browser_on_arrival() {
        let slot = Slot::<u32>::default();
        let log = Arc::default();
        slot.run(record(&log, "load"));
        assert_eq!(slot.abandon(), None);
        assert_eq!(slot.arrived(&9), Arrival::Close);
        assert!(log.lock().unwrap().is_empty());
        assert_eq!(slot.live(), None);
    }

    #[test]
    fn letting_go_of_a_live_page_hands_back_its_browser() {
        let slot = Slot::<u32>::default();
        slot.arrived(&4);
        assert_eq!(slot.abandon(), Some(4));
        assert_eq!(slot.abandon(), None);
        let log = Arc::default();
        slot.run(record(&log, "late"));
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn only_the_first_browser_counts() {
        let slot = Slot::<u32>::default();
        assert_eq!(slot.arrived(&1), Arrival::Kept);
        assert_eq!(slot.arrived(&2), Arrival::Ignored);
        assert_eq!(slot.live(), Some(1));
    }

    #[test]
    fn a_failed_create_drops_waiting_work() {
        let slot = Slot::<u32>::default();
        let log = Arc::default();
        slot.run(record(&log, "load"));
        slot.fail();
        assert_eq!(slot.arrived(&5), Arrival::Ignored);
        assert!(log.lock().unwrap().is_empty());
    }
}
