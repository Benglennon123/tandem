//! A two-finger swipe between spaces: how far it went, how fast it was going
//! when the fingers left, and where it settles.
//!
//! The slide after a flick starts at the speed the fingers had, so the spaces
//! feel thrown, not played back. Times are seconds on any steady clock.

use crate::tokens::motion;

/// Fraction of the sidebar's width a swipe must travel to switch spaces.
const FRACTION: f64 = 0.22;
/// The least a swipe must travel to switch spaces, in points.
const LEAST: f64 = 40.0;
/// How far ahead a flick counts, in seconds: a short quick swipe switches as a
/// long slow one does.
const AHEAD: f64 = 0.12;
/// How much recent movement the speed remembers, in seconds.
const MEMORY: f64 = 0.03;
/// Fingers that rested this long before lifting throw nothing, in seconds.
const REST: f64 = 0.08;

/// A swipe in progress.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Swipe {
    total: f64,
    velocity: f64,
    last: f64,
}

impl Swipe {
    /// Fingers touched down at `now`.
    #[must_use]
    pub const fn new(now: f64) -> Self {
        Self {
            total: 0.0,
            velocity: 0.0,
            last: now,
        }
    }

    /// How far the fingers went, in points. Positive is to the right.
    #[must_use]
    pub const fn total(&self) -> f64 {
        self.total
    }

    /// The fingers moved `dx` points by `now`.
    pub fn moved(&mut self, dx: f64, now: f64) {
        // Events can arrive bunched up. The floor keeps two at once from
        // reading as an endless speed.
        let dt = (now - self.last).max(0.001);
        let fresh = 1.0 - (-dt / MEMORY).exp();
        self.velocity += (dx / dt - self.velocity) * fresh;
        self.total += dx;
        self.last = now;
    }

    /// The speed the fingers left at, in points a second. Zero after a rest.
    fn thrown(&self, now: f64) -> f64 {
        if now - self.last > REST {
            0.0
        } else {
            self.velocity
        }
    }

    /// Which way the swipe goes once the fingers lift at `now`: `Some(true)` for
    /// the next space, `Some(false)` for the one before, `None` to slide back.
    #[must_use]
    pub fn step(&self, width: f64, now: f64) -> Option<bool> {
        let reach = self.total + self.thrown(now) * AHEAD;
        let far = reach.abs() >= (width * FRACTION).max(LEAST);
        // Flicking back the other way changes your mind. It never skips past.
        (far && reach * self.total > 0.0).then_some(self.total < 0.0)
    }

    /// How long the slide to rest takes, in seconds. `switched` says whether the
    /// space changed. A throw starts at the fingers' own speed, within
    /// `settle` and the shortest `layout`.
    #[must_use]
    pub fn settle_secs(&self, switched: bool, width: f64, now: f64) -> f64 {
        let way = self.total.signum();
        let (room, speed) = if switched {
            ((width - self.total.abs()).max(0.0), self.thrown(now) * way)
        } else {
            (self.total.abs(), -self.thrown(now) * way)
        };
        if speed <= 0.0 {
            return motion::LAYOUT_MIN;
        }
        (motion::Ease::Out.start_slope() * room / speed).clamp(motion::SETTLE, motion::LAYOUT_MIN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: f64 = 240.0;

    /// A swipe of `n` events 8 ms apart, `dx` points each, and when it ended.
    fn swipe(dx: f64, n: u32) -> (Swipe, f64) {
        let mut s = Swipe::new(0.0);
        let mut t = 0.0;
        for _ in 0..n {
            t += 0.008;
            s.moved(dx, t);
        }
        (s, t)
    }

    #[test]
    fn a_long_slow_swipe_switches() {
        let (s, t) = swipe(-1.0, 80);
        assert_eq!(s.step(WIDTH, t), Some(true));
        let (s, t) = swipe(1.0, 80);
        assert_eq!(s.step(WIDTH, t), Some(false));
    }

    #[test]
    fn a_short_flick_switches_but_a_nudge_does_not() {
        let (flick, t) = swipe(-8.0, 4);
        assert!(flick.total().abs() < LEAST);
        assert_eq!(flick.step(WIDTH, t), Some(true));
        let (nudge, t) = swipe(-1.0, 10);
        assert_eq!(nudge.step(WIDTH, t), None);
    }

    #[test]
    fn resting_before_lifting_throws_nothing() {
        let (s, t) = swipe(-8.0, 4);
        assert_eq!(s.step(WIDTH, t + 0.2), None);
    }

    #[test]
    fn flicking_back_stays() {
        let (mut s, mut t) = swipe(-6.0, 12);
        for _ in 0..6 {
            t += 0.008;
            s.moved(8.0, t);
        }
        assert!(s.total() < 0.0);
        assert_eq!(s.step(WIDTH, t), None);
    }

    #[test]
    fn a_harder_throw_settles_sooner_and_never_out_of_range() {
        let secs = |dx| {
            let (s, t) = swipe(dx, 5);
            s.settle_secs(true, WIDTH, t)
        };
        assert!(secs(-40.0) < secs(-2.0));
        for dx in [-0.1, -2.0, -10.0, -40.0, -200.0] {
            assert!((motion::SETTLE..=motion::LAYOUT_MIN).contains(&secs(dx)));
        }
    }

    #[test]
    fn two_events_at_once_stay_finite() {
        let mut s = Swipe::new(1.0);
        s.moved(-10.0, 1.0);
        s.moved(-10.0, 1.0);
        assert!(s.thrown(1.0).is_finite());
    }
}
