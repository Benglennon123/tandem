//! The hangs part of the report: how many, which were felt, where the main thread
//! was, and what to blame.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::HANG_BUDGET;
use crate::kind::Shown;
use crate::stack::{Frame, Place};
use crate::tally::{Hang, HangTally};

/// Main thread hangs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HangRow {
    /// Hangs over 100 ms.
    pub count: u64,
    /// Per hour of running.
    pub per_hour: f64,
    /// The longest, in milliseconds.
    pub max_ms: u64,
    /// Hangs over the 250 ms budget, as far as the histogram can tell.
    pub over_budget: u64,
    /// The kept hangs by what was running, most first.
    pub during: Vec<(String, u64)>,
    /// Hangs while tandem was in front, the ones the human felt.
    #[serde(default)]
    pub front: u64,
    /// The longest of them, in milliseconds.
    #[serde(default)]
    pub front_max_ms: u64,
    /// Hangs by where the main thread was, in report order.
    #[serde(default)]
    pub places: Vec<(Place, u64)>,
    /// The kept hangs felt in front, by what to blame, most time first.
    #[serde(default)]
    pub culprits: Vec<CulpritRow>,
    /// The longest kept hang felt in front, with its stack.
    #[serde(default)]
    pub longest_front: Option<Hang>,
}

/// One thing blamed for hangs felt in front.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CulpritRow {
    /// What to blame, or the place when there was nothing to name.
    pub culprit: String,
    /// Where it sat.
    pub place: Place,
    /// Kept hangs it caused.
    pub count: u64,
    /// Their total length, in milliseconds.
    pub total_ms: u64,
    /// The longest, in milliseconds.
    pub max_ms: u64,
}

impl HangRow {
    /// The row for `hangs` over `hours` of running.
    pub(super) fn of(hangs: &HangTally, hours: f64) -> HangRow {
        let mut during: BTreeMap<String, u64> = BTreeMap::new();
        for hang in &hangs.kept {
            *during.entry(hang.during.clone()).or_default() += 1;
        }
        let mut during: Vec<(String, u64)> = during.into_iter().collect();
        during.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let lengths = &hangs.lengths;
        #[allow(clippy::cast_precision_loss)]
        let per_hour = if hours > 0.0 {
            lengths.count as f64 / hours
        } else {
            0.0
        };
        let felt = || hangs.kept.iter().filter(|h| h.shown == Shown::Front);
        HangRow {
            count: lengths.count,
            per_hour: (per_hour * 10.0).round() / 10.0,
            max_ms: lengths.max_us / 1000,
            over_budget: lengths.count - lengths.at_most(HANG_BUDGET),
            during,
            front: hangs.front.count,
            front_max_ms: hangs.front.max_us / 1000,
            places: Place::ALL
                .iter()
                .filter_map(|p| hangs.places.get(p).map(|n| (*p, *n)))
                .collect(),
            culprits: culprits(felt()),
            longest_front: felt().max_by_key(|h| h.ms).cloned(),
        }
    }

    /// Writes the hangs section.
    pub(super) fn render(&self, out: &mut String) {
        let _ = writeln!(
            out,
            "\nhangs: {} over 100 ms, {:.1} per hour, longest {} ms, {} over 250 ms",
            self.count, self.per_hour, self.max_ms, self.over_budget
        );
        let _ = writeln!(
            out,
            "  {} in front, longest {} ms",
            self.front, self.front_max_ms
        );
        if !self.places.is_empty() {
            let places: Vec<String> = self
                .places
                .iter()
                .map(|(p, n)| format!("{n} {}", p.name()))
                .collect();
            let _ = writeln!(out, "  where: {}", places.join(", "));
        }
        for (during, n) in self.during.iter().take(5) {
            let _ = writeln!(out, "  {n:>4}  during {during}");
        }
        if !self.culprits.is_empty() {
            let _ = writeln!(
                out,
                "\nfelt hangs by culprit, of the longest kept\n  count  total ms  max ms  place      culprit"
            );
            for r in self.culprits.iter().take(10) {
                let _ = writeln!(
                    out,
                    "  {:>5}  {:>8}  {:>6}  {:<9}  {}",
                    r.count,
                    r.total_ms,
                    r.max_ms,
                    r.place.name(),
                    r.culprit
                );
            }
        }
        if let Some(hang) = self.longest_front.as_ref().filter(|h| !h.stack.is_empty()) {
            let _ = writeln!(
                out,
                "\nlongest felt hang, {} ms, during {}:",
                hang.ms, hang.during
            );
            for frame in hang.stack.iter().take(16) {
                let _ = writeln!(out, "  {}", frame_line(frame));
            }
        }
    }
}

/// Hangs grouped by culprit, most time first.
fn culprits<'a>(hangs: impl Iterator<Item = &'a Hang>) -> Vec<CulpritRow> {
    let mut rows: BTreeMap<String, CulpritRow> = BTreeMap::new();
    for hang in hangs {
        let name = hang
            .culprit
            .clone()
            .unwrap_or_else(|| hang.place.name().to_owned());
        let row = rows.entry(name.clone()).or_insert(CulpritRow {
            culprit: name,
            place: hang.place,
            count: 0,
            total_ms: 0,
            max_ms: 0,
        });
        row.count += 1;
        row.total_ms += hang.ms;
        row.max_ms = row.max_ms.max(hang.ms);
    }
    let mut rows: Vec<CulpritRow> = rows.into_values().collect();
    rows.sort_by(|a, b| {
        b.total_ms
            .cmp(&a.total_ms)
            .then_with(|| a.culprit.cmp(&b.culprit))
    });
    rows
}

/// One stack frame as a line: image, then symbol or offset.
fn frame_line(frame: &Frame) -> String {
    match &frame.symbol {
        Some(symbol) => format!("{:<28} {symbol}", frame.image),
        None => format!("{:<28} +{:#x}", frame.image, frame.offset),
    }
}
