//! The pages served part of the report: how each page the human waited on was
//! served, and the wait on each.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::served::{Served, ServedTally};

/// Pages the human waited on, by how they were served.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServedRow {
    /// Pages in all.
    pub count: u64,
    /// One row per source seen, in [`Served::ALL`] order.
    pub sources: Vec<ServedSourceRow>,
}

/// One source's pages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServedSourceRow {
    /// The source.
    pub served: Served,
    /// Pages it served.
    pub count: u64,
    /// The median wait in milliseconds. None when the wait is not timed.
    pub p50_ms: Option<u64>,
    /// The 90th percentile wait.
    pub p90_ms: Option<u64>,
}

impl ServedRow {
    /// The row for `tally`.
    pub(super) fn of(tally: &ServedTally) -> ServedRow {
        let sources = Served::ALL
            .iter()
            .filter(|s| tally.count(**s) > 0)
            .map(|&served| {
                let wait = tally.waits.get(&served).filter(|h| !h.is_empty());
                ServedSourceRow {
                    served,
                    count: tally.count(served),
                    p50_ms: wait.map(|h| h.percentile_ms(50)),
                    p90_ms: wait.map(|h| h.percentile_ms(90)),
                }
            })
            .collect();
        ServedRow {
            count: tally.total(),
            sources,
        }
    }

    /// Writes the section, if any page was served.
    pub(super) fn render(&self, out: &mut String) {
        if self.count == 0 {
            return;
        }
        let _ = writeln!(out, "\npages served: {}", self.count);
        let _ = writeln!(out, "served by         pages  share  p50 ms  p90 ms");
        let ms = |v: Option<u64>| v.map_or_else(|| "-".to_owned(), |v| v.to_string());
        for r in &self.sources {
            let share = (r.count * 100).checked_div(self.count).unwrap_or(0);
            let _ = writeln!(
                out,
                "{:<16} {:>6}  {:>4}%  {:>6}  {:>6}",
                r.served.name(),
                r.count,
                share,
                ms(r.p50_ms),
                ms(r.p90_ms)
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn sources_list_in_order_with_their_waits() {
        let mut t = ServedTally::default();
        t.record(Served::Cold, Some(Duration::from_millis(800)));
        t.record(Served::Frame, None);
        t.record(Served::AheadCommandbar, Some(Duration::ZERO));
        t.record(Served::Cold, Some(Duration::from_millis(1200)));
        let row = ServedRow::of(&t);
        assert_eq!(row.count, 4);
        let order: Vec<Served> = row.sources.iter().map(|r| r.served).collect();
        assert_eq!(
            order,
            vec![Served::AheadCommandbar, Served::Frame, Served::Cold]
        );
        assert_eq!(row.sources[0].p50_ms, Some(0));
        assert_eq!(row.sources[1].p50_ms, None);
        let mut text = String::new();
        row.render(&mut text);
        assert!(text.contains("pages served: 4"), "{text}");
        assert!(text.contains("frame"), "{text}");
        assert!(text.contains("50%"), "{text}");
    }

    #[test]
    fn nothing_served_writes_nothing() {
        let mut text = String::new();
        ServedRow::default().render(&mut text);
        assert!(text.is_empty());
    }
}
