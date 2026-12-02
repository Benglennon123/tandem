//! The one engine for the whole process, loaded on a background thread.
//!
//! Until it is ready, [`shared`] returns `None` and every request goes through.

use std::sync::{Once, OnceLock};
use std::time::Instant;

use crate::Blocker;
use crate::blocker::BUILTIN;

static SHARED: OnceLock<Blocker> = OnceLock::new();

/// The built-in engine, once [`load_in_background`] has loaded it.
#[must_use]
pub fn shared() -> Option<&'static Blocker> {
    SHARED.get()
}

/// Starts loading the built-in engine on a thread of its own. Later calls do
/// nothing. Logs `what=adblock` with the time it took and its size.
pub fn load_in_background() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new()
            .name("adblock-load".to_owned())
            .spawn(load);
        if let Err(error) = spawned {
            tracing::warn!(%error, "ad blocking will not start");
        }
    });
}

fn load() {
    let start = Instant::now();
    match Blocker::builtin() {
        Ok(blocker) => {
            let _ = SHARED.set(blocker);
            let elapsed_us = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
            tracing::info!(
                target: "tandem::perf",
                what = "adblock",
                elapsed_us,
                bytes = BUILTIN.len(),
                "ad blocking loaded"
            );
        }
        Err(error) => tracing::warn!(%error, "ad blocking did not load"),
    }
}
