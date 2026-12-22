//! Frees Chromium's caches once the human has left tandem for a while.
//!
//! While tandem is in the background, nobody is looking at its pages, so the
//! decoded images and caches Chromium keeps for speed only hold memory. Once tandem
//! has been inactive at two checks in a row, a minute or two, the shell asks
//! Chromium to drop them, as macOS would when memory runs low. It asks again every
//! few checks while tandem stays away, since pages that keep running, such as mail
//! or chat, fill their caches again. When the human comes back, pages decode what
//! they show again. See `tandem_engine_cef::pressure` and docs/performance.md.

use std::cell::RefCell;

pub(crate) mod front;

/// Inactive checks in a row before caches are first freed.
const AWAY_CHECKS: u32 = 2;

/// Checks between frees while the app stays inactive.
const AGAIN_EVERY: u32 = 5;

/// How long the app has been away.
#[derive(Debug, Default)]
struct Away {
    /// Checks in a row that found the app inactive.
    checks: u32,
}

impl Away {
    /// Takes one check. Returns true when caches should be freed now.
    fn observe(&mut self, active: bool) -> bool {
        if active {
            *self = Self::default();
            return false;
        }
        self.checks = self.checks.saturating_add(1);
        self.checks >= AWAY_CHECKS && (self.checks - AWAY_CHECKS).is_multiple_of(AGAIN_EVERY)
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
        relieve(tandem_memory::feel::Relief::Background);
    }
}

/// Frees Chromium's caches and notes in the memory history what that gave back,
/// sampling just before and a few seconds after on a thread of its own.
fn relieve(relief: tandem_memory::feel::Relief) {
    let sent = tandem_memory::log_relief(relief, tandem_memory::RELIEF_SETTLE, || {
        tandem_engine_cef::embed::post_to_ui(|| {
            tandem_engine_cef::pressure::relieve_memory();
        });
    });
    if let Err(error) = sent {
        tracing::debug!(%error, "freeing caches without noting what it gave back");
        tandem_engine_cef::pressure::relieve_memory();
    }
}

/// Whether tandem counts as the active app now, see [`in_front`]. The unload
/// rules for the human's time away ask it. Call on the main thread.
pub(super) fn is_active() -> bool {
    in_front(front::since_start())
}

/// Whether the app counts as in front `secs` seconds after launch: active, or
/// held in front by the benchmark. Call on the main thread.
fn in_front(secs: f64) -> bool {
    let front: Option<f64> = std::env::var(FRONT_ENV).ok().and_then(|s| s.parse().ok());
    front.is_some_and(|f| secs < f)
        || objc2_app_kit::NSRunningApplication::currentApplication().isActive()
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
    fn frees_after_two_checks_away_then_every_five() {
        let mut away = Away::default();
        let freed: Vec<u32> = (1..=13).filter(|_| away.observe(false)).collect();
        assert_eq!(freed, [2, 7, 12]);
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
