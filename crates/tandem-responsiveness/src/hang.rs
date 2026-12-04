//! Main thread hangs: a watcher thread pings the main thread every 50 ms and
//! counts how long each ping waits.
//!
//! A ping is a tiny task posted to the main thread's queue. A free main thread
//! answers within a millisecond. When it takes longer than [`HANG`], the main thread
//! was stuck that long, and nothing the human did could show. The watcher notes
//! what was running once a ping passes the threshold, while the stall is still on,
//! so the hang names its cause rather than whatever ran after it.
//!
//! The watcher only posts a new ping once the last one came back, so a long hang
//! is one hang, not many. It wakes 20 times a second and the main thread runs one
//! empty task each time, which costs microseconds.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::recorder::{self, current_activity, now_secs};
use crate::tally::Hang;
use crate::{HANG, HANG_BUDGET};

/// How often the watcher pings.
pub const PING_EVERY: Duration = Duration::from_millis(50);

/// What the activity reads when nothing named it.
const UNNAMED: &str = "other";

/// The state of the ping in flight. Plain data, so it is tested without threads.
#[derive(Debug, Default)]
pub struct HangDetector {
    next: u64,
    outstanding: Option<Ping>,
}

#[derive(Debug)]
struct Ping {
    id: u64,
    sent: Instant,
    /// What was running when the ping passed the threshold.
    during: Option<&'static str>,
}

impl HangDetector {
    /// Starts a ping at `now`. None while one is still out.
    pub fn send(&mut self, now: Instant) -> Option<u64> {
        if self.outstanding.is_some() {
            return None;
        }
        self.next += 1;
        self.outstanding = Some(Ping {
            id: self.next,
            sent: now,
            during: None,
        });
        Some(self.next)
    }

    /// Looks at the ping in flight. The first time it is past [`HANG`], notes
    /// `during` and returns how long it has waited.
    pub fn check(
        &mut self,
        now: Instant,
        during: impl FnOnce() -> Option<&'static str>,
    ) -> Option<Duration> {
        let ping = self.outstanding.as_mut()?;
        let waited = now.saturating_duration_since(ping.sent);
        if waited <= HANG || ping.during.is_some() {
            return None;
        }
        ping.during = Some(during().unwrap_or(UNNAMED));
        Some(waited)
    }

    /// The main thread answered ping `id` at `now`. Returns the hang it shows,
    /// if it waited longer than [`HANG`].
    pub fn answer(&mut self, id: u64, now: Instant) -> Option<(Duration, &'static str)> {
        let ping = self.outstanding.take_if(|p| p.id == id)?;
        let waited = now.saturating_duration_since(ping.sent);
        (waited > HANG).then(|| (waited, ping.during.unwrap_or(UNNAMED)))
    }
}

/// A job for the main thread.
pub type MainJob = Box<dyn FnOnce() + Send>;

/// Starts the watcher thread. `post` puts a job on the main thread's queue and
/// returns false once the app is going away, which stops the watcher.
pub fn watch(post: impl Fn(MainJob) -> bool + Send + 'static) -> std::io::Result<()> {
    let detector = Arc::new(Mutex::new(HangDetector::default()));
    std::thread::Builder::new()
        .name("tandem-hang-watch".to_owned())
        .spawn(move || {
            loop {
                let sent = lock(&detector).send(Instant::now());
                if let Some(id) = sent {
                    let detector = Arc::clone(&detector);
                    let job: MainJob = Box::new(move || {
                        let answered = lock(&detector).answer(id, Instant::now());
                        if let Some((waited, during)) = answered {
                            hung(waited, during);
                        }
                    });
                    if !post(job) {
                        return;
                    }
                }
                std::thread::sleep(PING_EVERY);
                let started = lock(&detector).check(Instant::now(), current_activity);
                if let Some(waited) = started {
                    tracing::debug!(
                        target: "tandem::perf",
                        waited_ms = whole_ms(waited),
                        "main thread stalled"
                    );
                }
            }
        })?;
    Ok(())
}

fn lock(detector: &Mutex<HangDetector>) -> std::sync::MutexGuard<'_, HangDetector> {
    detector.lock().unwrap_or_else(PoisonError::into_inner)
}

fn whole_ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// Logs and records one hang.
fn hung(waited: Duration, during: &'static str) {
    let ms = whole_ms(waited);
    if waited > HANG_BUDGET {
        tracing::warn!(target: "tandem::perf", what = "hang", ms, during, "main thread hang");
    } else {
        tracing::info!(target: "tandem::perf", what = "hang", ms, during, "main thread hang");
    }
    recorder::record_hang(Hang {
        at: now_secs(),
        ms,
        during: during.to_owned(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_quick_answer_is_no_hang() {
        let t0 = Instant::now();
        let mut d = HangDetector::default();
        let id = d.send(t0);
        assert_eq!(id, Some(1));
        assert_eq!(d.check(t0 + ms(50), || Some("render")), None);
        assert_eq!(d.answer(1, t0 + ms(51)), None);
    }

    #[test]
    fn only_one_ping_is_out_at_a_time() {
        let t0 = Instant::now();
        let mut d = HangDetector::default();
        assert_eq!(d.send(t0), Some(1));
        assert_eq!(d.send(t0 + ms(50)), None);
        let _ = d.answer(1, t0 + ms(60));
        assert_eq!(d.send(t0 + ms(100)), Some(2));
    }

    #[test]
    fn a_slow_answer_is_a_hang_named_by_what_ran_when_it_stalled() {
        let t0 = Instant::now();
        let mut d = HangDetector::default();
        let _ = d.send(t0);
        assert_eq!(d.check(t0 + ms(100), || Some("tab switch")), None);
        assert_eq!(d.check(t0 + ms(150), || Some("tab switch")), Some(ms(150)));
        // Later checks do not rename it or log it again.
        assert_eq!(d.check(t0 + ms(300), || Some("refresh")), None);
        assert_eq!(d.answer(1, t0 + ms(320)), Some((ms(320), "tab switch")));
    }

    #[test]
    fn a_hang_nobody_named_reads_other() {
        let t0 = Instant::now();
        let mut d = HangDetector::default();
        let _ = d.send(t0);
        let _ = d.check(t0 + ms(200), || None);
        assert_eq!(d.answer(1, t0 + ms(210)), Some((ms(210), "other")));
    }

    #[test]
    fn a_hang_that_ends_between_checks_still_counts() {
        let t0 = Instant::now();
        let mut d = HangDetector::default();
        let _ = d.send(t0);
        assert_eq!(d.answer(1, t0 + ms(140)), Some((ms(140), "other")));
    }

    #[test]
    fn a_stale_answer_is_ignored() {
        let t0 = Instant::now();
        let mut d = HangDetector::default();
        let _ = d.send(t0);
        assert_eq!(d.answer(7, t0 + ms(500)), None);
        assert!(d.answer(1, t0 + ms(500)).is_some());
    }
}
