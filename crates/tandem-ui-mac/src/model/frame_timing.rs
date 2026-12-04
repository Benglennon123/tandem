//! Matching chrome actions to the frame that shows them.
//!
//! An action starts at its input's timestamp: the key press or click that asked for
//! it, in seconds since boot as macOS stamps events. The chrome changes its views in
//! that event's handler, and Core Animation commits the change as the run loop goes
//! idle. The display link's first callback after that targets the frame that shows
//! it, so the action ends at that callback's target time. Both clocks count seconds
//! since boot, so they subtract.
//!
//! The first frame is the one that matters: it is when the human sees the chrome
//! answer, even if an animation then runs on.

use std::time::Duration;

use tandem_responsiveness::Action;

/// An action with no frame this long after its input is missed: its window was
/// hidden, or the display asleep.
pub const GIVE_UP: Duration = Duration::from_secs(1);

/// Most actions waiting at once. More are dropped, oldest first.
const MOST: usize = 8;

/// Actions waiting for their frame.
#[derive(Debug, Default)]
pub struct FrameTimer {
    waiting: Vec<(Action, f64)>,
}

/// A finished action: how long from its input to its frame, or `None` if missed.
pub type Timed = (Action, Option<Duration>);

impl FrameTimer {
    /// Starts timing `action` from the input stamped `input_at`. A second action
    /// from the same input is ignored, so a close that also switches tabs counts
    /// once, as a close.
    pub fn begin(&mut self, action: Action, input_at: f64) {
        if self.waiting.iter().any(|&(_, at)| at == input_at) {
            return;
        }
        if self.waiting.len() == MOST {
            self.waiting.remove(0);
        }
        self.waiting.push((action, input_at));
    }

    /// Whether an action already started from the input stamped `input_at`.
    #[must_use]
    pub fn started_from(&self, input_at: f64) -> bool {
        self.waiting.iter().any(|&(_, at)| at == input_at)
    }

    /// Whether any action waits for a frame.
    #[must_use]
    pub fn is_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// A frame is about to show at `target`. Ends every waiting action with it,
    /// and misses any older than [`GIVE_UP`].
    pub fn frame(&mut self, target: f64) -> Vec<Timed> {
        self.waiting
            .drain(..)
            .map(|(action, at)| {
                let took = Duration::try_from_secs_f64(target - at).unwrap_or_default();
                (action, (took <= GIVE_UP).then_some(took))
            })
            .collect()
    }

    /// Misses every action waiting since before `now - GIVE_UP`, for windows that
    /// show no frames.
    pub fn expire(&mut self, now: f64) -> Vec<Timed> {
        let limit = now - GIVE_UP.as_secs_f64();
        let (old, fresh): (Vec<_>, Vec<_>) =
            self.waiting.drain(..).partition(|&(_, at)| at < limit);
        self.waiting = fresh;
        old.into_iter().map(|(action, _)| (action, None)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn an_action_ends_at_the_next_frame() {
        let mut t = FrameTimer::default();
        t.begin(Action::TabSwitch, 100.0);
        assert!(t.is_waiting());
        let done = t.frame(100.020);
        assert_eq!(done.len(), 1);
        let (action, took) = done[0];
        assert_eq!(action, Action::TabSwitch);
        let took = took.unwrap_or_default();
        assert!(took >= ms(19) && took <= ms(21), "{took:?}");
        assert!(!t.is_waiting());
        assert!(t.frame(100.030).is_empty());
    }

    #[test]
    fn one_input_starts_one_action() {
        let mut t = FrameTimer::default();
        t.begin(Action::CloseTab, 50.0);
        assert!(t.started_from(50.0));
        t.begin(Action::TabSwitch, 50.0);
        let done = t.frame(50.01);
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].0, Action::CloseTab);
    }

    #[test]
    fn two_inputs_before_a_frame_both_end_on_it() {
        let mut t = FrameTimer::default();
        t.begin(Action::TabSwitch, 10.000);
        t.begin(Action::TabSwitch, 10.004);
        let done = t.frame(10.016);
        assert_eq!(done.len(), 2);
        assert!(done.iter().all(|(_, took)| took.is_some()));
    }

    #[test]
    fn a_frame_too_late_is_a_miss() {
        let mut t = FrameTimer::default();
        t.begin(Action::SidebarToggle, 10.0);
        assert_eq!(t.frame(12.0), vec![(Action::SidebarToggle, None)]);
    }

    #[test]
    fn a_frame_stamped_before_the_input_reads_zero() {
        let mut t = FrameTimer::default();
        t.begin(Action::NewTab, 10.0);
        assert_eq!(t.frame(9.999), vec![(Action::NewTab, Some(Duration::ZERO))]);
    }

    #[test]
    fn expire_misses_only_old_actions() {
        let mut t = FrameTimer::default();
        t.begin(Action::SplitToggle, 1.0);
        t.begin(Action::TabSwitch, 2.5);
        assert_eq!(t.expire(3.0), vec![(Action::SplitToggle, None)]);
        assert!(t.started_from(2.5));
    }

    #[test]
    fn a_flood_keeps_only_the_newest() {
        let mut t = FrameTimer::default();
        for i in 0..20 {
            t.begin(Action::TabSwitch, f64::from(i) / 1000.0);
        }
        assert_eq!(t.frame(0.05).len(), MOST);
    }
}
