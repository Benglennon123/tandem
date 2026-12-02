//! The figures under an agent's name on the agents page: its tabs, steps, runs and
//! how long it has been at work.

use std::time::{Duration, SystemTime};

use super::lines::{HistoryKind, HistoryLine};

/// One figure, such as "5" over "steps".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    /// The figure.
    pub value: String,
    /// What it counts, in a word.
    pub label: &'static str,
}

impl Fact {
    fn count(n: usize, one: &'static str, many: &'static str) -> Self {
        Self {
            value: n.to_string(),
            label: if n == 1 { one } else { many },
        }
    }
}

/// The figures for a task: `tabs` while it is live, then steps, runs and time.
pub(super) fn facts(
    tabs: Option<usize>,
    lines: &[HistoryLine],
    started: SystemTime,
    until: SystemTime,
) -> Vec<Fact> {
    let steps = lines.iter().filter(|l| l.kind == HistoryKind::Step).count();
    let runs = lines.iter().map(|l| l.run).max().unwrap_or(0);
    let mut out = Vec::new();
    if let Some(tabs) = tabs {
        out.push(Fact::count(tabs, "tab", "tabs"));
    }
    out.push(Fact::count(steps, "step", "steps"));
    out.push(Fact::count(runs as usize, "run", "runs"));
    out.push(Fact {
        value: span(until.duration_since(started).unwrap_or_default()),
        label: "time",
    });
    out
}

/// A length of time in its two largest units, such as "12 s", "40 min" or "2 h 5 min".
#[must_use]
pub fn span(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..60 => format!("{s} s"),
        60..3_600 => format!("{} min", s / 60),
        _ if (s % 3_600) / 60 == 0 => format!("{} h", s / 3_600),
        _ => format!("{} h {} min", s / 3_600, (s % 3_600) / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_read_in_their_two_largest_units() {
        assert_eq!(span(Duration::from_secs(12)), "12 s");
        assert_eq!(span(Duration::from_secs(40 * 60 + 5)), "40 min");
        assert_eq!(span(Duration::from_secs(7_200)), "2 h");
        assert_eq!(span(Duration::from_secs(7_500)), "2 h 5 min");
    }

    #[test]
    fn facts_count_steps_and_runs() {
        let mut a = HistoryLine::new(HistoryKind::Step, "clicked More");
        a.run = 2;
        let b = HistoryLine::new(HistoryKind::Page, "Example");
        let t = SystemTime::UNIX_EPOCH;
        let f = facts(Some(1), &[a, b], t, t + Duration::from_secs(90));
        let shown: Vec<(String, &str)> = f.into_iter().map(|f| (f.value, f.label)).collect();
        assert_eq!(
            shown,
            [
                ("1".into(), "tab"),
                ("1".into(), "step"),
                ("2".into(), "runs"),
                ("1 min".into(), "time")
            ]
        );
    }
}
