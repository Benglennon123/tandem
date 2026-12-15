//! Main thread hangs: a watcher thread pings the main thread every 50 ms and
//! counts how long each ping waits.
//!
//! A ping is a tiny task posted to Chromium's task queue on the main thread. A free
//! main thread answers within a millisecond. When it takes longer than [`HANG`],
//! the main thread was stuck that long, or Chromium's queue was held up. Once a
//! ping passes the threshold, while the stall is still on, the watcher looks: what
//! tandem named as running, whether tandem was in front, and a stack sample of the
//! main thread (see [`crate::sampler`] and [`crate::stack`]). So the hang names its
//! cause rather than whatever ran after it, and a main thread idle in its run loop
//! reads as a wait, not a block.
//!
//! The watcher only posts a new ping once the last one came back, so a long hang
//! is one hang, not many. It wakes 20 times a second and the main thread runs one
//! empty task each time, which costs microseconds.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::kind::Shown;
use crate::recorder::{self, current_activity, now_secs};
use crate::stack::{self, Frame, Place};
use crate::tally::Hang;
use crate::{HANG, HANG_BUDGET};

/// How often the watcher pings.
pub const PING_EVERY: Duration = Duration::from_millis(50);

/// An unsampled hang longer than this outlasted two of the watcher's looks, so
/// the watcher was held up too: the whole app stalled, not just its main thread.
const STALLED_AFTER: Duration = HANG.saturating_add(PING_EVERY.saturating_mul(2));

/// What the activity reads when nothing named it.
const UNNAMED: &str = "other";

/// What the watcher saw while a ping was stuck.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Look {
    /// What tandem named as running, or `other`.
    pub during: &'static str,
    /// Whether tandem was in front.
    pub shown: Shown,
    /// Where the main thread was.
    pub place: Place,
    /// What to blame, from the stack.
    pub culprit: Option<String>,
    /// The stack, innermost first.
    pub frames: Vec<Frame>,
}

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
    /// Whether the watcher has started looking.
    looked: bool,
    /// What it saw, once it has.
    look: Option<Look>,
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
            looked: false,
            look: None,
        });
        Some(self.next)
    }

    /// The ping in flight, the first time it is past [`HANG`] at `now`, with how
    /// long it has waited. The caller then looks and hands what it saw to
    /// [`note`](Self::note).
    pub fn due(&mut self, now: Instant) -> Option<(u64, Duration)> {
        let ping = self.outstanding.as_mut()?;
        let waited = now.saturating_duration_since(ping.sent);
        if waited <= HANG || ping.looked {
            return None;
        }
        ping.looked = true;
        Some((ping.id, waited))
    }

    /// Keeps what the watcher saw for ping `id`, if it is still out.
    pub fn note(&mut self, id: u64, look: Look) {
        if let Some(ping) = self.outstanding.as_mut().filter(|p| p.id == id) {
            ping.look = Some(look);
        }
    }

    /// The main thread answered ping `id` at `now`. Returns the hang it shows, if
    /// it waited longer than [`HANG`], with what the watcher saw, if it looked.
    pub fn answer(&mut self, id: u64, now: Instant) -> Option<(Duration, Option<Look>)> {
        let ping = self.outstanding.take_if(|p| p.id == id)?;
        let waited = now.saturating_duration_since(ping.sent);
        (waited > HANG).then_some((waited, ping.look))
    }
}

/// A job for the main thread.
pub type MainJob = Box<dyn FnOnce() + Send>;

/// Starts the watcher thread. Call on the main thread, which is the one it
/// samples. `post` puts a job on the main thread's queue and returns false once
/// the app is going away, which stops the watcher.
pub fn watch(post: impl Fn(MainJob) -> bool + Send + 'static) -> std::io::Result<()> {
    let detector = Arc::new(Mutex::new(HangDetector::default()));
    let main = Sampler::this_thread();
    std::thread::Builder::new()
        .name("tandem-hang-watch".to_owned())
        .spawn(move || {
            loop {
                let sent = lock(&detector).send(Instant::now());
                if let Some(id) = sent {
                    let detector = Arc::clone(&detector);
                    let job: MainJob = Box::new(move || {
                        let answered = lock(&detector).answer(id, Instant::now());
                        if let Some((waited, look)) = answered {
                            hung(waited, look);
                        }
                    });
                    if !post(job) {
                        return;
                    }
                }
                std::thread::sleep(PING_EVERY);
                let due = lock(&detector).due(Instant::now());
                if let Some((id, waited)) = due {
                    // Looked at outside the lock, so the main thread's answer
                    // never waits on a sample.
                    let look = main.look();
                    tracing::debug!(
                        target: "tandem::perf",
                        waited_ms = whole_ms(waited),
                        place = look.place.name(),
                        "main thread stalled"
                    );
                    lock(&detector).note(id, look);
                }
            }
        })?;
    Ok(())
}

/// Samples the main thread where the platform allows it.
struct Sampler {
    #[cfg(target_os = "macos")]
    target: crate::sampler::Target,
    own: String,
}

impl Sampler {
    fn this_thread() -> Sampler {
        Sampler {
            #[cfg(target_os = "macos")]
            target: crate::sampler::Target::this_thread(),
            own: own_image(),
        }
    }

    /// What the main thread is doing now.
    fn look(&self) -> Look {
        #[cfg(target_os = "macos")]
        let frames = self.target.sample();
        #[cfg(not(target_os = "macos"))]
        let frames = Vec::new();
        Look {
            during: current_activity().unwrap_or(UNNAMED),
            shown: recorder::shown(),
            place: stack::place(&frames, &self.own),
            culprit: stack::culprit(&frames, &self.own),
            frames,
        }
    }
}

/// tandem's executable name, which frames of tandem's own code carry.
pub(crate) fn own_image() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

fn lock(detector: &Mutex<HangDetector>) -> std::sync::MutexGuard<'_, HangDetector> {
    detector.lock().unwrap_or_else(PoisonError::into_inner)
}

fn whole_ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// The hang to record from how long a ping waited and what the watcher saw. A
/// hang that ended before the watcher looked is unsampled, with tandem's state
/// as it is now, or stalled when it lasted long enough that the watcher should
/// have looked. Only hangs over the budget keep their stack.
fn hang_of(waited: Duration, look: Option<Look>, at: u64, shown_now: Shown) -> Hang {
    let look = look.unwrap_or(Look {
        during: UNNAMED,
        shown: shown_now,
        place: if waited > STALLED_AFTER {
            Place::Stalled
        } else {
            Place::Unsampled
        },
        ..Look::default()
    });
    Hang {
        at,
        ms: whole_ms(waited),
        during: look.during.to_owned(),
        shown: look.shown,
        place: look.place,
        culprit: look.culprit,
        stack: if waited > HANG_BUDGET {
            look.frames
        } else {
            Vec::new()
        },
    }
}

/// Logs and records one hang.
fn hung(waited: Duration, look: Option<Look>) {
    let hang = hang_of(waited, look, now_secs(), recorder::shown());
    let (ms, during) = (hang.ms, hang.during.as_str());
    let (shown, place) = (hang.shown.name(), hang.place.name());
    let culprit = hang.culprit.as_deref().unwrap_or("");
    if waited > HANG_BUDGET {
        tracing::warn!(target: "tandem::perf", what = "hang", ms, during, shown, place, culprit, "main thread hang");
    } else {
        tracing::info!(target: "tandem::perf", what = "hang", ms, during, shown, place, culprit, "main thread hang");
    }
    recorder::record_hang(hang);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn look(during: &'static str) -> Look {
        Look {
            during,
            shown: Shown::Front,
            place: Place::Tandem,
            culprit: Some("tandem_ui_mac::render".into()),
            frames: vec![Frame {
                image: "tandem".into(),
                offset: 1,
                symbol: None,
            }],
        }
    }

    #[test]
    fn a_quick_answer_is_no_hang() {
        let t0 = Instant::now();
        let mut d = HangDetector::default();
        let id = d.send(t0);
        assert_eq!(id, Some(1));
        assert_eq!(d.due(t0 + ms(50)), None);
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
    fn a_slow_answer_carries_what_the_watcher_saw_when_it_stalled() {
        let t0 = Instant::now();
        let mut d = HangDetector::default();
        let _ = d.send(t0);
        assert_eq!(d.due(t0 + ms(100)), None);
        assert_eq!(d.due(t0 + ms(150)), Some((1, ms(150))));
        d.note(1, look("tab switch"));
        // It is looked at once.
        assert_eq!(d.due(t0 + ms(300)), None);
        assert_eq!(
            d.answer(1, t0 + ms(320)),
            Some((ms(320), Some(look("tab switch"))))
        );
    }

    #[test]
    fn a_look_for_a_ping_already_answered_is_dropped() {
        let t0 = Instant::now();
        let mut d = HangDetector::default();
        let _ = d.send(t0);
        let _ = d.due(t0 + ms(150));
        let _ = d.answer(1, t0 + ms(160));
        let _ = d.send(t0 + ms(200));
        d.note(1, look("late"));
        assert_eq!(d.answer(2, t0 + ms(400)), Some((ms(200), None)));
    }

    #[test]
    fn a_hang_that_ends_between_checks_is_unsampled() {
        let t0 = Instant::now();
        let mut d = HangDetector::default();
        let _ = d.send(t0);
        let (waited, seen) = d.answer(1, t0 + ms(140)).unwrap_or_default();
        let hang = hang_of(waited, seen, 9, Shown::Behind);
        assert_eq!(hang.ms, 140);
        assert_eq!(hang.during, "other");
        assert_eq!(hang.shown, Shown::Behind);
        assert_eq!(hang.place, Place::Unsampled);
    }

    #[test]
    fn a_long_hang_the_watcher_never_looked_at_is_stalled() {
        let t0 = Instant::now();
        let mut d = HangDetector::default();
        let _ = d.send(t0);
        let (waited, seen) = d.answer(1, t0 + ms(900)).unwrap_or_default();
        let hang = hang_of(waited, seen, 9, Shown::Behind);
        assert_eq!(hang.place, Place::Stalled);
        let edge = hang_of(STALLED_AFTER, None, 9, Shown::Behind);
        assert_eq!(edge.place, Place::Unsampled);
    }

    #[test]
    fn only_a_hang_over_the_budget_keeps_its_stack() {
        let short = hang_of(ms(200), Some(look("render")), 1, Shown::Unknown);
        assert!(short.stack.is_empty());
        assert_eq!(short.culprit.as_deref(), Some("tandem_ui_mac::render"));
        assert_eq!(short.shown, Shown::Front);
        let long = hang_of(ms(400), Some(look("render")), 1, Shown::Unknown);
        assert_eq!(long.stack.len(), 1);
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
