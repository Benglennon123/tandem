//! Frees Chromium's caches once the human has left tandem for a while.
//!
//! While tandem is in the background, nobody is looking at its pages, so the
//! decoded images and caches Chromium keeps for speed only hold memory. Once tandem
//! has been inactive at two checks in a row, a minute or two, the shell asks
//! Chromium to drop them, as macOS would when memory runs low. It asks once per
//! time away. When the human comes back, pages decode what they show again. See
//! `tandem_engine_cef::pressure` and docs/performance.md.

use std::cell::RefCell;

/// Inactive checks in a row before caches are freed.
const AWAY_CHECKS: u32 = 2;

/// Whether the app has been away long enough to free caches.
#[derive(Debug, Default)]
struct Away {
    /// Checks in a row that found the app inactive.
    checks: u32,
    /// Caches were freed during this time away.
    relieved: bool,
}

impl Away {
    /// Takes one check. Returns true when caches should be freed now.
    fn observe(&mut self, active: bool) -> bool {
        if active {
            *self = Self::default();
            return false;
        }
        self.checks = self.checks.saturating_add(1);
        if self.relieved || self.checks < AWAY_CHECKS {
            return false;
        }
        self.relieved = true;
        true
    }
}

thread_local! {
    /// The time away so far. Touched only on the main thread.
    static AWAY: RefCell<Away> = RefCell::new(Away::default());
}

/// Set by the memory benchmark: for this many seconds after launch the app counts
/// as in front. The benchmark launches every browser in the background, but a
/// person browses with the browser in front, so without it tandem would free
/// caches while tabs are still being opened, which no other browser does.
const FRONT_ENV: &str = "TANDEM_BENCH_FRONT_SECS";

/// Called once a minute on the main thread, `minute` minutes after launch.
pub(super) fn check(minute: u64) {
    let front = std::env::var(FRONT_ENV).ok().and_then(|s| s.parse().ok());
    let active = held_in_front(minute, front)
        || objc2_app_kit::NSRunningApplication::currentApplication().isActive();
    if AWAY.with(|a| a.borrow_mut().observe(active)) {
        tandem_engine_cef::pressure::relieve_memory();
    }
}

/// Whether the check at `minute` falls inside the benchmark's `front` seconds.
fn held_in_front(minute: u64, front: Option<u64>) -> bool {
    front.is_some_and(|secs| minute.saturating_mul(60) < secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_benchmark_holds_the_app_in_front_until_its_idle_phase() {
        assert!(!held_in_front(1, None));
        assert!(held_in_front(1, Some(600)));
        assert!(held_in_front(9, Some(600)));
        assert!(!held_in_front(10, Some(600)));
    }

    #[test]
    fn frees_once_after_two_checks_away() {
        let mut away = Away::default();
        assert!(!away.observe(false));
        assert!(away.observe(false));
        assert!(!away.observe(false));
        assert!(!away.observe(false));
    }

    #[test]
    fn coming_back_starts_over() {
        let mut away = Away::default();
        assert!(!away.observe(false));
        assert!(!away.observe(true));
        assert!(!away.observe(false));
        assert!(away.observe(false));
        assert!(!away.observe(true));
        assert!(!away.observe(false));
        assert!(away.observe(false));
    }

    #[test]
    fn never_frees_while_active() {
        let mut away = Away::default();
        for _ in 0..5 {
            assert!(!away.observe(true));
        }
    }
}
