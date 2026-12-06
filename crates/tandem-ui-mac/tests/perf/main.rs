//! Time budgets for work that runs while the human types or switches tabs.
//!
//! Each case runs once to warm up, then a few more times, and keeps the fastest
//! run: the one a busy machine disturbed least. Budgets sit several times above
//! what the case measured in a debug build, so only a real regression fails.
//! The measured numbers are in `docs/performance.md`.
//!
//! To see them: `just perf`.

// Fixtures and helpers sit outside `#[test]` functions. A failure there is a test failure.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod actions;
mod command;
mod favicon;
mod fixtures;
mod predict;
mod session;
mod sidebar;

use std::sync::{Mutex, MutexGuard, Once, PoisonError};
use std::time::{Duration, Instant};

/// Timed runs per case, after the warm up.
const RUNS: usize = 5;

/// Cases in this binary take turns, so one never times another's work.
static SERIAL: Mutex<()> = Mutex::new(());

/// Holds the turn. Fixtures take it too while they build.
pub(crate) fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A budget in milliseconds.
pub(crate) const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Fails if the fastest run of `case` takes longer than `budget`.
pub(crate) fn within(what: &str, budget: Duration, mut case: impl FnMut()) {
    within_each(what, budget, || (), |()| case());
}

/// Like [`within`], but each run gets fresh input from `setup`, which is not timed.
pub(crate) fn within_each<T>(
    what: &str,
    budget: Duration,
    mut setup: impl FnMut() -> T,
    mut case: impl FnMut(T),
) {
    logs();
    let _turn = serial();
    case(setup());
    let best = (0..RUNS)
        .map(|_| {
            let input = setup();
            let start = Instant::now();
            case(input);
            start.elapsed()
        })
        .min()
        .unwrap_or_default();
    let (best_us, budget_us) = (best.as_micros(), budget.as_micros());
    tracing::info!(target: "perf", what, best_us, budget_us, "measured");
    assert!(
        best <= budget,
        "{what} took {best:?} at best of {RUNS} runs, over its budget of {budget:?}"
    );
}

fn logs() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
            .with_test_writer()
            .try_init();
    });
}
