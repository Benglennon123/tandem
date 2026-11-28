//! The order of quitting, as plain data with no CEF calls.
//!
//! Cmd+Q must feel immediate, but Chromium needs time to close its browsers and
//! shut down. So quitting runs in two parts. First the app's quit hooks run at once
//! on the UI thread: they save what the human expects to keep and take every window
//! off screen. Then Chromium closes and shuts down out of sight. [`Quit`] makes sure
//! the first part runs once, however many times quitting is asked for, and times
//! each step for the logs.

#![cfg_attr(not(feature = "cef"), allow(dead_code))]

use std::time::{Duration, Instant};

/// Work to run on the UI thread at the very start of quitting.
pub(crate) type QuitHook = Box<dyn FnOnce()>;

/// One quit, from the first request to the process exiting.
#[derive(Default)]
pub(crate) struct Quit {
    hooks: Vec<QuitHook>,
    started: Option<Instant>,
}

impl Quit {
    /// Adds a hook. Hooks run in the order they were added. A hook added after
    /// quitting started never runs.
    pub(crate) fn add(&mut self, hook: QuitHook) {
        if self.started.is_none() {
            self.hooks.push(hook);
        }
    }

    /// Starts quitting at `now` and hands back the hooks to run. `None` if quitting
    /// had already started, so a second Cmd+Q, or the last window closing during
    /// the quit, does nothing.
    pub(crate) fn start(&mut self, now: Instant) -> Option<Vec<QuitHook>> {
        if self.started.is_some() {
            return None;
        }
        self.started = Some(now);
        Some(std::mem::take(&mut self.hooks))
    }

    /// Time since quitting started, or `None` before then.
    pub(crate) fn elapsed(&self, now: Instant) -> Option<Duration> {
        self.started
            .map(|start| now.saturating_duration_since(start))
    }
}

/// Milliseconds as a whole number, for log fields.
pub(crate) fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use super::*;

    fn recorder(log: &Rc<RefCell<Vec<&'static str>>>, name: &'static str) -> QuitHook {
        let log = Rc::clone(log);
        Box::new(move || log.borrow_mut().push(name))
    }

    #[test]
    fn hooks_run_once_in_order() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut quit = Quit::default();
        quit.add(recorder(&log, "save"));
        quit.add(recorder(&log, "hide"));
        let now = Instant::now();
        for hook in quit.start(now).unwrap_or_default() {
            hook();
        }
        assert_eq!(*log.borrow(), ["save", "hide"]);
        assert!(
            quit.start(now).is_none(),
            "a second quit must not run hooks again"
        );
        assert_eq!(*log.borrow(), ["save", "hide"]);
    }

    #[test]
    fn hook_added_after_start_never_runs() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut quit = Quit::default();
        let _ = quit.start(Instant::now());
        quit.add(recorder(&log, "late"));
        assert!(quit.start(Instant::now()).is_none());
        assert!(log.borrow().is_empty());
    }

    #[test]
    fn elapsed_counts_from_start() {
        let mut quit = Quit::default();
        let start = Instant::now();
        assert_eq!(quit.elapsed(start), None);
        let _ = quit.start(start);
        let later = start + Duration::from_millis(250);
        assert_eq!(quit.elapsed(later), Some(Duration::from_millis(250)));
        // A second start keeps the first time.
        let _ = quit.start(later);
        assert_eq!(quit.elapsed(later).map(millis), Some(250));
    }

    #[test]
    fn millis_saturates() {
        assert_eq!(millis(Duration::from_millis(1500)), 1500);
        assert_eq!(millis(Duration::MAX), u64::MAX);
    }
}
