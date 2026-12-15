//! What each cache relief freed, for `just mem-history`.
//!
//! tandem sends Chromium a moderate memory pressure notification while the human
//! is idle in front and while tandem sits in the background. Each one leaves a
//! [`super::Note::Relief`] with the browser process and the whole tree just
//! before and a few seconds after. [`ReliefRow`] sums those up per kind.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use super::Note;

/// Which relief fired.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Relief {
    /// In front, after a quiet stretch with no input, load or switch.
    Front,
    /// While tandem was not the active app.
    Background,
}

impl Relief {
    /// Both kinds, in the order reports show them.
    pub const ALL: [Relief; 2] = [Relief::Front, Relief::Background];

    /// The kind's slot in a per-kind array.
    #[must_use]
    pub fn index(self) -> usize {
        match self {
            Relief::Front => 0,
            Relief::Background => 1,
        }
    }

    /// The word reports use.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Relief::Front => "front",
            Relief::Background => "background",
        }
    }
}

/// One kind of relief over a span of history. Sizes are medians in megabytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReliefRow {
    /// How many fired.
    pub count: usize,
    /// The browser process just before.
    pub browser_before_mb: u64,
    /// The browser process a few seconds after.
    pub browser_after_mb: u64,
    /// What the browser process gave back. Negative when it grew.
    pub browser_freed_mb: i64,
    /// What the whole tree gave back. Negative when it grew.
    pub total_freed_mb: i64,
}

impl ReliefRow {
    /// One row per [`Relief`], by [`Relief::index`], from the relief notes in `notes`.
    #[must_use]
    pub fn of(notes: &[&Note]) -> [ReliefRow; 2] {
        let mut kinds: [Vec<[u64; 4]>; 2] = Default::default();
        for note in notes {
            if let Note::Relief {
                relief,
                browser_before_mb,
                browser_after_mb,
                total_before_mb,
                total_after_mb,
                ..
            } = **note
            {
                kinds[relief.index()].push([
                    browser_before_mb,
                    browser_after_mb,
                    total_before_mb,
                    total_after_mb,
                ]);
            }
        }
        kinds.map(|k| ReliefRow::from(&k))
    }

    fn from(sizes: &[[u64; 4]]) -> ReliefRow {
        let freed = |b: u64, a: u64| {
            i64::try_from(b).unwrap_or(i64::MAX) - i64::try_from(a).unwrap_or(i64::MAX)
        };
        ReliefRow {
            count: sizes.len(),
            browser_before_mb: median(sizes.iter().map(|s| s[0])),
            browser_after_mb: median(sizes.iter().map(|s| s[1])),
            browser_freed_mb: median_signed(sizes.iter().map(|s| freed(s[0], s[1]))),
            total_freed_mb: median_signed(sizes.iter().map(|s| freed(s[2], s[3]))),
        }
    }

    /// The lines `just mem-history` prints, or nothing when no relief fired.
    #[must_use]
    pub fn text(rows: &[ReliefRow; 2]) -> String {
        let mut out = String::new();
        if rows.iter().all(|r| r.count == 0) {
            return out;
        }
        let _ = writeln!(
            out,
            "\n  cache reliefs, medians: browser before and after, freed by the browser and in all"
        );
        let _ = writeln!(
            out,
            "  {:<11} {:>5} {:>9} {:>9} {:>9} {:>9}",
            "", "fired", "before", "after", "browser", "total"
        );
        for relief in Relief::ALL {
            let r = rows[relief.index()];
            let _ = writeln!(
                out,
                "  {:<11} {:>5} {:>6} MB {:>6} MB {:>6} MB {:>6} MB",
                relief.label(),
                r.count,
                r.browser_before_mb,
                r.browser_after_mb,
                r.browser_freed_mb,
                r.total_freed_mb,
            );
        }
        out
    }
}

fn median(values: impl Iterator<Item = u64>) -> u64 {
    let mut v: Vec<u64> = values.collect();
    v.sort_unstable();
    v.get(v.len().saturating_sub(1) / 2).copied().unwrap_or(0)
}

fn median_signed(values: impl Iterator<Item = i64>) -> i64 {
    let mut v: Vec<i64> = values.collect();
    v.sort_unstable();
    v.get(v.len().saturating_sub(1) / 2).copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relief(relief: Relief, browser: [u64; 2], total: [u64; 2]) -> Note {
        Note::Relief {
            at: 1,
            pid: 7,
            relief,
            browser_before_mb: browser[0],
            browser_after_mb: browser[1],
            total_before_mb: total[0],
            total_after_mb: total[1],
        }
    }

    #[test]
    fn rows_take_medians_per_kind() {
        let notes = [
            relief(Relief::Front, [180, 90], [700, 560]),
            relief(Relief::Front, [160, 100], [600, 520]),
            relief(Relief::Front, [150, 155], [500, 510]),
            relief(Relief::Background, [200, 120], [900, 700]),
        ];
        let notes: Vec<&Note> = notes.iter().collect();
        let rows = ReliefRow::of(&notes);
        let front = rows[Relief::Front.index()];
        assert_eq!(front.count, 3);
        assert_eq!(
            (front.browser_before_mb, front.browser_after_mb),
            (160, 100)
        );
        assert_eq!((front.browser_freed_mb, front.total_freed_mb), (60, 80));
        assert_eq!(rows[Relief::Background.index()].browser_freed_mb, 80);
    }

    #[test]
    fn a_relief_that_grew_reads_negative() {
        let notes = [relief(Relief::Front, [150, 155], [500, 510])];
        let notes: Vec<&Note> = notes.iter().collect();
        let front = ReliefRow::of(&notes)[0];
        assert_eq!((front.browser_freed_mb, front.total_freed_mb), (-5, -10));
    }

    #[test]
    fn text_is_empty_until_a_relief_fires() {
        assert!(ReliefRow::text(&[ReliefRow::default(); 2]).is_empty());
        let notes = [relief(Relief::Background, [200, 120], [900, 700])];
        let notes: Vec<&Note> = notes.iter().collect();
        let text = ReliefRow::text(&ReliefRow::of(&notes));
        assert!(
            text.contains("background      1    200 MB    120 MB     80 MB    200 MB"),
            "{text}"
        );
    }

    #[test]
    fn notes_round_trip_without_a_url_or_title() -> Result<(), serde_json::Error> {
        let note = relief(Relief::Front, [180, 90], [700, 560]);
        let line = serde_json::to_string(&note)?;
        assert!(line.starts_with(r#"{"kind":"relief""#), "{line}");
        assert!(line.contains(r#""relief":"front""#), "{line}");
        assert_eq!(serde_json::from_str::<Note>(&line)?, note);
        Ok(())
    }
}
