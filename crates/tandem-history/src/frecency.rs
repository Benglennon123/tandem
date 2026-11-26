//! Frecency: how often and how recently a page was visited, as one number.
//!
//! The score is the weighted visit count times a weight for the age of the last
//! visit. A visit by the human counts fully. A visit by an agent counts a quarter,
//! so pages an agent crawled do not crowd out the human's own sites.

use std::time::{Duration, SystemTime};

use crate::HistoryEntry;

/// How much one agent visit counts, next to one human visit.
pub const AGENT_WEIGHT: f64 = 0.25;

const DAY: u64 = 24 * 60 * 60;

/// Weight for the age of the last visit. Recent pages count more. Never zero.
#[must_use]
pub fn recency_weight(age: Duration) -> f64 {
    match age.as_secs() / DAY {
        0..4 => 100.0,
        4..14 => 70.0,
        14..31 => 50.0,
        31..90 => 30.0,
        _ => 10.0,
    }
}

/// Frecency of a history entry at `now`. Higher ranks first.
#[must_use]
pub fn frecency(entry: &HistoryEntry, now: SystemTime) -> f64 {
    let age = now.duration_since(entry.last_visit).unwrap_or_default();
    let visits = f64::from(entry.human_visits) + AGENT_WEIGHT * f64::from(entry.agent_visits);
    visits * recency_weight(age)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Visitor;

    fn entry(human: u32, agent: u32, days_ago: u64, now: SystemTime) -> HistoryEntry {
        HistoryEntry {
            url: "https://a.test/".into(),
            title: String::new(),
            human_visits: human,
            agent_visits: agent,
            last_visit: now - Duration::from_secs(days_ago * DAY),
            last_visitor: Visitor::Human,
        }
    }

    #[test]
    fn recent_beats_old_at_equal_counts() {
        let now = SystemTime::now();
        assert!(frecency(&entry(3, 0, 1, now), now) > frecency(&entry(3, 0, 20, now), now));
    }

    #[test]
    fn frequent_beats_rare_at_equal_age() {
        let now = SystemTime::now();
        assert!(frecency(&entry(10, 0, 2, now), now) > frecency(&entry(2, 0, 2, now), now));
    }

    #[test]
    fn many_old_visits_can_beat_one_new_visit() {
        let now = SystemTime::now();
        assert!(frecency(&entry(20, 0, 60, now), now) > frecency(&entry(1, 0, 0, now), now));
    }

    #[test]
    fn agent_visits_count_a_quarter() {
        let now = SystemTime::now();
        let human = frecency(&entry(1, 0, 1, now), now);
        let agent = frecency(&entry(0, 4, 1, now), now);
        assert!((human - agent).abs() < f64::EPSILON);
        assert!(frecency(&entry(2, 0, 1, now), now) > frecency(&entry(0, 7, 1, now), now));
    }

    #[test]
    fn weight_steps_down_and_never_hits_zero() {
        let w = |d: u64| recency_weight(Duration::from_secs(d * DAY));
        assert!(w(0) > w(5) && w(5) > w(20) && w(20) > w(60) && w(60) > w(400));
        assert!(w(10_000) > 0.0);
    }

    #[test]
    fn a_visit_in_the_future_counts_as_now() {
        let now = SystemTime::now();
        let mut e = entry(1, 0, 0, now);
        e.last_visit = now + Duration::from_secs(60);
        assert!((frecency(&e, now) - 100.0).abs() < f64::EPSILON);
    }
}
