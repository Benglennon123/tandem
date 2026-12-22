//! Frees Chromium's caches while tandem is in front and nobody is using it.
//!
//! Behind `TANDEM_FRONT_RELIEF_SECS`, 10 s by default, 0 turns it off. Once there has been no
//! keyboard, mouse or trackpad input, no page load and no tab switch for that many
//! seconds, the shell sends the same moderate memory pressure notification the
//! background relief sends. It sends once per quiet stretch, and again every few
//! minutes while the stretch lasts. Any input, load or switch starts a new
//! stretch. See docs/performance.md.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType};

/// How often the timer thread looks at the idle time.
const CHECK: Duration = Duration::from_secs(5);

/// Seconds between frees while one quiet stretch lasts.
const AGAIN_SECS: f64 = 300.0;

/// `kCGAnyInputEventType`: every kind of input event.
const ANY_INPUT: CGEventType = CGEventType(u32::MAX);

/// When the shell started, the zero for the times below.
fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

/// Seconds since the shell started.
pub(super) fn since_start() -> f64 {
    epoch().elapsed().as_secs_f64()
}

/// Milliseconds after [`epoch`] of the last page load change or tab switch.
static LAST_ACTIVITY_MS: AtomicU64 = AtomicU64::new(0);

/// A page started or stopped loading, or a tab was shown. Starts a new stretch.
pub(crate) fn page_activity() {
    let ms = u64::try_from(epoch().elapsed().as_millis()).unwrap_or(u64::MAX);
    LAST_ACTIVITY_MS.store(ms, Ordering::Relaxed);
}

/// Quiet seconds before a free when the flag is unset.
const DEFAULT_SECS: f64 = 10.0;

/// The quiet seconds the flag asks for, or `None` when it is off.
fn quiet_secs() -> Option<f64> {
    parse_secs(tandem_core::flags::FRONT_RELIEF_SECS.value().as_deref())
}

/// Reads the flag's value: unset means [`DEFAULT_SECS`], 0 or anything unreadable means off.
fn parse_secs(value: Option<&str>) -> Option<f64> {
    let Some(value) = value else {
        return Some(DEFAULT_SECS);
    };
    let secs: f64 = value.trim().parse().ok()?;
    (secs.is_finite() && secs > 0.0).then_some(secs)
}

/// Starts the timer when the flag is on.
pub(crate) fn start() {
    epoch();
    let Some(after) = quiet_secs() else {
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("tandem-front-relief".to_owned())
        .spawn(move || {
            loop {
                std::thread::sleep(CHECK);
                let idle = idle_secs();
                if idle < after {
                    continue;
                }
                let now = epoch().elapsed().as_secs_f64();
                let posted = tandem_engine_cef::embed::post_to_ui(move || {
                    if super::in_front(now) && observe(now, idle, after) {
                        tracing::debug!(target: "tandem::perf", what = "front relief", idle_s = idle, "freeing caches in front");
                        super::relieve(tandem_memory::feel::Relief::Front);
                    }
                });
                if !posted {
                    return;
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "caches will not be freed in front");
    }
}

/// Seconds since the last input or page activity, whichever is later.
fn idle_secs() -> f64 {
    let input = CGEventSource::seconds_since_last_event_type(
        CGEventSourceStateID::CombinedSessionState,
        ANY_INPUT,
    );
    let last = Duration::from_millis(LAST_ACTIVITY_MS.load(Ordering::Relaxed));
    let pages = epoch().elapsed().saturating_sub(last).as_secs_f64();
    input.min(pages)
}

/// The quiet stretch so far.
static QUIET: Mutex<Quiet> = Mutex::new(Quiet { freed_at: None });

/// Takes one look on the main thread. Returns true when caches should go now.
fn observe(now: f64, idle: f64, after: f64) -> bool {
    QUIET
        .lock()
        .map(|mut quiet| quiet.observe(now, idle, after))
        .unwrap_or(false)
}

/// When caches were last freed, to free once per quiet stretch.
#[derive(Debug, Default)]
struct Quiet {
    /// Seconds after launch of the last free.
    freed_at: Option<f64>,
}

impl Quiet {
    /// At `now`, after `idle` quiet seconds, with `after` asked for. Returns true
    /// when caches should be freed now.
    fn observe(&mut self, now: f64, idle: f64, after: f64) -> bool {
        if idle < after {
            return false;
        }
        let stretch_began = now - idle;
        let due = match self.freed_at {
            Some(at) => at < stretch_began || now - at >= AGAIN_SECS,
            None => true,
        };
        if due {
            self.freed_at = Some(now);
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frees_once_per_quiet_stretch() {
        let mut quiet = Quiet::default();
        assert!(!quiet.observe(10.0, 5.0, 20.0));
        assert!(quiet.observe(30.0, 20.0, 20.0));
        assert!(!quiet.observe(35.0, 25.0, 20.0));
        assert!(!quiet.observe(300.0, 290.0, 20.0));
    }

    #[test]
    fn frees_again_after_a_while_in_one_stretch() {
        let mut quiet = Quiet::default();
        assert!(quiet.observe(30.0, 20.0, 20.0));
        assert!(quiet.observe(330.0, 320.0, 20.0));
    }

    #[test]
    fn a_new_stretch_frees_again() {
        let mut quiet = Quiet::default();
        assert!(quiet.observe(30.0, 20.0, 20.0));
        // Input at 40 s, quiet again from there.
        assert!(!quiet.observe(55.0, 15.0, 20.0));
        assert!(quiet.observe(60.0, 20.0, 20.0));
    }

    #[test]
    fn unset_means_ten_seconds_and_zero_means_off() {
        assert_eq!(parse_secs(None), Some(DEFAULT_SECS));
        assert_eq!(parse_secs(Some(" 30 ")), Some(30.0));
        assert_eq!(parse_secs(Some("0")), None);
        assert_eq!(parse_secs(Some("off")), None);
    }
}
