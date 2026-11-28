//! Logs a Chromium shutdown that runs long, while it is still running.
//!
//! `CefShutdown` returns only once Chromium has finished the background work it
//! must not drop, such as SQLite transactions started at launch. On a busy disk
//! that work can take seconds. Chromium's own teardown watchdog ends the process
//! with `_exit` 10 s after shutdown begins, so a stuck shutdown never logs its end.
//! [`ShutdownWatch`] logs at fixed points before that, so the log shows how long
//! it ran. See docs/performance.md.

#![cfg_attr(not(feature = "cef"), allow(dead_code))]

#[cfg(feature = "cef")]
use std::{sync::mpsc::Sender, thread::JoinHandle};
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

/// When a shutdown still running logs, measured from its start. All are before
/// Chromium's 10 s teardown watchdog.
pub(crate) const CHECKPOINTS: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(8),
];

/// Watches one shutdown from [`ShutdownWatch::start`] to [`ShutdownWatch::finish`].
#[cfg(feature = "cef")]
pub(crate) struct ShutdownWatch {
    done: Sender<()>,
    thread: Option<JoinHandle<()>>,
}

#[cfg(feature = "cef")]
impl ShutdownWatch {
    /// Starts watching. `quit_elapsed_ms` is the time since quitting began, so
    /// the lines it logs line up with the other quit lines.
    pub(crate) fn start(quit_elapsed_ms: Option<u64>) -> Self {
        let (done, wait) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("tandem-shutdown-watch".to_owned())
            .spawn(move || {
                watch(&wait, &CHECKPOINTS, |ran| {
                    let shutdown_ms = millis(ran);
                    tracing::warn!(
                        shutdown_ms,
                        elapsed_ms = quit_elapsed_ms.map(|q| q.saturating_add(shutdown_ms)),
                        "cef still shutting down"
                    );
                });
            });
        let thread = match spawned {
            Ok(thread) => Some(thread),
            Err(error) => {
                tracing::warn!(%error, "slow cef shutdowns will not be logged");
                None
            }
        };
        Self { done, thread }
    }

    /// Stops watching, once shutdown has returned.
    pub(crate) fn finish(mut self) {
        let _ = self.done.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Calls `on_slow` with the time run so far at each checkpoint passed before
/// `done` fires or closes. Checkpoints are in ascending order.
fn watch(done: &Receiver<()>, checkpoints: &[Duration], mut on_slow: impl FnMut(Duration)) {
    let started = Instant::now();
    for &checkpoint in checkpoints {
        let left = checkpoint.saturating_sub(started.elapsed());
        match done.recv_timeout(left) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => on_slow(started.elapsed()),
        }
    }
}

/// Whole milliseconds, saturating.
fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_fast_shutdown_logs_nothing() {
        let (done, wait) = mpsc::channel();
        done.send(()).unwrap();
        let mut slow = Vec::new();
        watch(&wait, &[Duration::from_millis(50)], |d| slow.push(d));
        assert!(slow.is_empty());
    }

    #[test]
    fn a_closed_channel_stops_the_watch() {
        let (done, wait) = mpsc::channel::<()>();
        drop(done);
        let mut slow = Vec::new();
        watch(&wait, &[Duration::from_millis(50)], |d| slow.push(d));
        assert!(slow.is_empty());
    }

    #[test]
    fn a_slow_shutdown_logs_at_every_checkpoint_in_order() {
        let (_done, wait) = mpsc::channel::<()>();
        let checkpoints = [Duration::from_millis(5), Duration::from_millis(15)];
        let mut slow = Vec::new();
        watch(&wait, &checkpoints, |d| slow.push(d));
        assert_eq!(slow.len(), 2);
        assert!(slow[0] >= checkpoints[0]);
        assert!(slow[1] >= checkpoints[1]);
    }

    #[test]
    fn finishing_between_checkpoints_stops_the_rest() {
        let (done, wait) = mpsc::channel();
        let (seen, slow) = mpsc::channel();
        let checkpoints = [Duration::from_millis(5), Duration::from_secs(30)];
        let watcher = std::thread::spawn(move || {
            watch(&wait, &checkpoints, |d| seen.send(d).unwrap());
        });
        slow.recv().unwrap();
        done.send(()).unwrap();
        watcher.join().unwrap();
        assert!(slow.try_recv().is_err());
    }

    #[test]
    fn checkpoints_come_before_chromiums_watchdog() {
        assert!(CHECKPOINTS.windows(2).all(|w| w[0] < w[1]));
        assert!(CHECKPOINTS.iter().all(|c| *c < Duration::from_secs(10)));
    }
}
