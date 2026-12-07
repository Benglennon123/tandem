//! The fetch queue: jobs in the order asked, except that a site someone is
//! looking at now goes to the front.
//!
//! The fetchers share one queue. [`FetchQueue::pop`] blocks until there is a
//! job, or returns `None` once the queue is closed and empty. Most jobs join
//! the back. One asked with `first`, such as a tile the welcome is showing,
//! joins the front, and one already waiting moves there.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, PoisonError};

/// Jobs waiting for a fetcher, keyed by origin.
pub(crate) struct FetchQueue<J> {
    jobs: Mutex<Jobs<J>>,
    ready: Condvar,
}

/// The waiting jobs, and whether more may come.
struct Jobs<J> {
    waiting: VecDeque<(String, J)>,
    closed: bool,
}

impl<J> FetchQueue<J> {
    /// An empty queue.
    pub(crate) fn new() -> Self {
        Self {
            jobs: Mutex::new(Jobs {
                waiting: VecDeque::new(),
                closed: false,
            }),
            ready: Condvar::new(),
        }
    }

    /// Adds the job for origin `key`, at the front when `first`.
    pub(crate) fn push(&self, key: String, job: J, first: bool) {
        let mut jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
        if first {
            jobs.waiting.push_front((key, job));
        } else {
            jobs.waiting.push_back((key, job));
        }
        self.ready.notify_one();
    }

    /// Moves the waiting job for origin `key` to the front. Does nothing when
    /// none waits, such as when a fetcher already took it.
    pub(crate) fn promote(&self, key: &str) {
        let mut jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(at) = jobs.waiting.iter().position(|(k, _)| k == key)
            && let Some(job) = jobs.waiting.remove(at)
        {
            jobs.waiting.push_front(job);
        }
    }

    /// Says no more jobs will come. Fetchers finish what waits, then stop.
    pub(crate) fn close(&self) {
        self.jobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .closed = true;
        self.ready.notify_all();
    }

    /// Takes the next job, waiting until there is one. `None` once the queue
    /// is closed and empty.
    pub(crate) fn pop(&self) -> Option<J> {
        let mut jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some((_, job)) = jobs.waiting.pop_front() {
                return Some(job);
            }
            if jobs.closed {
                return None;
            }
            jobs = self
                .ready
                .wait(jobs)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// The waiting origins, front first.
    #[cfg(test)]
    fn keys(&self) -> Vec<String> {
        let jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
        jobs.waiting.iter().map(|(k, _)| k.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn jobs_run_in_order_asked() {
        let q = FetchQueue::new();
        q.push("a".into(), 1, false);
        q.push("b".into(), 2, false);
        assert_eq!((q.pop(), q.pop()), (Some(1), Some(2)));
    }

    #[test]
    fn a_site_in_view_goes_first() {
        let q = FetchQueue::new();
        q.push("a".into(), 1, false);
        q.push("b".into(), 2, false);
        q.push("c".into(), 3, true);
        assert_eq!(q.keys(), ["c", "a", "b"]);
    }

    #[test]
    fn a_waiting_site_moves_to_the_front() {
        let q = FetchQueue::new();
        for (i, k) in ["a", "b", "c"].into_iter().enumerate() {
            q.push(k.into(), i, false);
        }
        q.promote("c");
        q.promote("gone");
        assert_eq!(q.keys(), ["c", "a", "b"]);
    }

    #[test]
    fn pop_waits_for_a_job() {
        let q = Arc::new(FetchQueue::new());
        let waiter = Arc::clone(&q);
        let handle = std::thread::spawn(move || waiter.pop());
        q.push("a".into(), 7, false);
        assert_eq!(handle.join().ok(), Some(Some(7)));
    }

    #[test]
    fn closing_lets_waiters_go_after_the_last_job() {
        let q = Arc::new(FetchQueue::new());
        q.push("a".into(), 1, false);
        q.close();
        assert_eq!(q.pop(), Some(1));
        let waiter = Arc::clone(&q);
        let handle = std::thread::spawn(move || waiter.pop());
        assert_eq!(handle.join().ok(), Some(None));
    }
}
