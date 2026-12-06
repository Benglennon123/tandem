//! The predictor's model in the running app: [`Learned`], shared by every
//! window, built off the main thread from history and kept up to date one
//! visit at a time.
//!
//! The chrome reads history on a worker and hands the result to [`Live::install`].
//! Visits made while it loads wait in a queue, and those newer than the history
//! read join the model when it arrives. Clearing history clears the model and
//! starts a new load. The lock is only ever held for one visit or one swap, so
//! the main thread never waits on the load.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use super::Learned;

/// The model learns from at most this many of the most recent visits. A page
/// costs about 750 bytes, so this holds the model under about 7.5 MB at launch.
pub const VISITS_KEPT: usize = 10_000;

/// Visits kept while the model loads. Past this, the oldest go.
const PENDING_KEPT: usize = 256;

#[derive(Debug, Default)]
struct Inner {
    learned: Option<Learned>,
    pending: Vec<(String, SystemTime)>,
    /// Bumped by [`Live::clear`], so a load started before it is dropped.
    generation: u64,
}

/// The shared model. Cheap to share behind an `Arc`.
#[derive(Debug, Default)]
pub struct Live {
    inner: Mutex<Inner>,
}

impl Live {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The load to start: pass it back to [`Live::install`] with what was read.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.lock().generation
    }

    /// Installs a model built from history, unless history was cleared since the
    /// load began. Visits that waited, and are newer than the model's last visit,
    /// join it.
    pub fn install(&self, mut learned: Learned, generation: u64) {
        let mut inner = self.lock();
        if inner.generation != generation {
            return;
        }
        let through = learned.last_visit();
        for (url, at) in std::mem::take(&mut inner.pending) {
            if through.is_none_or(|t| at > t) {
                learned.observe(&url, at);
            }
        }
        inner.learned = Some(learned);
    }

    /// Records one visit by the human.
    pub fn observe(&self, url: &str, at: SystemTime) {
        let mut inner = self.lock();
        match &mut inner.learned {
            Some(learned) => learned.observe(url, at),
            None => {
                if inner.pending.len() >= PENDING_KEPT {
                    inner.pending.remove(0);
                }
                inner.pending.push((url.to_owned(), at));
            }
        }
    }

    /// Forgets everything, as after clearing history. Returns the generation of
    /// the load to start next.
    pub fn clear(&self) -> u64 {
        let mut inner = self.lock();
        inner.learned = None;
        inner.pending.clear();
        inner.generation += 1;
        inner.generation
    }

    /// Runs `f` on the model, or returns `None` while it loads.
    pub fn with<R>(&self, f: impl FnOnce(&Learned) -> R) -> Option<R> {
        self.lock().learned.as_ref().map(f)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    fn at(s: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_000_000 + s)
    }

    #[test]
    fn visits_made_while_loading_join_the_model() {
        let live = Live::default();
        let generation = live.generation();
        live.observe("https://a.test/", at(5));
        live.observe("https://b.test/", at(20));
        assert!(live.with(|_| ()).is_none());
        // The history read already holds the visit at 5.
        let learned = Learned::from_visits([("https://a.test/", at(5))]);
        live.install(learned, generation);
        let visits = live.with(|l| l.pages().iter().map(|p| p.visits).collect::<Vec<_>>());
        assert_eq!(visits, Some(vec![1, 1]));
        live.observe("https://a.test/", at(30));
        assert_eq!(live.with(|l| l.pages()[0].visits), Some(2));
    }

    #[test]
    fn a_load_from_before_a_clear_is_dropped() {
        let live = Live::default();
        let stale = live.generation();
        let fresh = live.clear();
        live.install(Learned::from_visits([("https://a.test/", at(1))]), stale);
        assert!(live.with(|_| ()).is_none());
        live.install(Learned::default(), fresh);
        assert_eq!(live.with(|l| l.pages().len()), Some(0));
    }

    #[test]
    fn the_queue_is_bounded() {
        let live = Live::default();
        for i in 0..1_000 {
            live.observe(&format!("https://a.test/{i}"), at(i));
        }
        live.install(Learned::default(), live.generation());
        assert_eq!(live.with(|l| l.pages().len()), Some(PENDING_KEPT));
    }
}
