//! Live counts of things a tab owns, such as its page view or its browser.
//!
//! A [`LiveCount`] is one atomic number, cheap enough to bump on every open and
//! close. Crates keep one per kind of resource in a `static` and log it when it
//! changes, so a leak shows as a count that never returns to zero.

use std::sync::atomic::{AtomicUsize, Ordering};

/// A number of live things, shared across threads.
#[derive(Debug, Default)]
pub struct LiveCount(AtomicUsize);

impl LiveCount {
    /// A count at zero. Usable in a `static`.
    #[must_use]
    pub const fn new() -> Self {
        Self(AtomicUsize::new(0))
    }

    /// The count now.
    #[must_use]
    pub fn get(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }

    /// Adds `n` and returns the new count.
    pub fn add(&self, n: usize) -> usize {
        self.0.fetch_add(n, Ordering::Relaxed).saturating_add(n)
    }

    /// Takes away `n`, never below zero, and returns the new count.
    pub fn sub(&self, n: usize) -> usize {
        let mut now = self.get();
        loop {
            let next = now.saturating_sub(n);
            match self
                .0
                .compare_exchange_weak(now, next, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return next,
                Err(actual) => now = actual,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_up_and_back_to_zero() {
        let count = LiveCount::new();
        assert_eq!(count.add(3), 3);
        assert_eq!(count.sub(1), 2);
        assert_eq!(count.sub(2), 0);
        assert_eq!(count.get(), 0);
    }

    #[test]
    fn never_goes_below_zero() {
        let count = LiveCount::new();
        count.add(1);
        assert_eq!(count.sub(5), 0);
    }

    #[test]
    fn counts_across_threads() {
        static COUNT: LiveCount = LiveCount::new();
        let threads: Vec<_> = (0..8)
            .map(|_| {
                std::thread::spawn(|| {
                    for _ in 0..1000 {
                        COUNT.add(1);
                        COUNT.sub(1);
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().expect("thread");
        }
        assert_eq!(COUNT.get(), 0);
    }
}
