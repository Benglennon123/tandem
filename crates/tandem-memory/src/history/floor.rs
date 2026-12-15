//! The memory floor: the lowest each process role has measured with one light
//! page loaded, and how far a stretch of history sits above it. The numbers and
//! where they come from are in `docs/research/memory-floor.md`.

use std::fmt::Write as _;

use super::Sample;
use crate::Pressure;
use crate::report::Role;

/// The lowest measured size of each role with one light page loaded, in MB.
/// Change these only with a measurement, and update the doc with it.
pub(crate) const FLOOR: [(Role, u64); 4] = [
    // `just mem-quick` with front relief, December 14 2026.
    (Role::Browser, 77),
    // ANGLE's base, about 75 MB, plus the front page's tiles, about 40 MB.
    (Role::Gpu, 115),
    // `just mem-quick`, December 14 2026.
    (Role::Utility, 21),
    // An empty renderer, about 13 MB, plus a light page, about 60 MB.
    (Role::Renderer, 73),
];

/// The share of minutes, lowest totals first, that count as quiet.
const QUIET_SHARE: usize = 10;

/// The floor table for `samples`, or `None` when no sample had one page loaded
/// under normal pressure. Only those count: more pages add pages, and pressure
/// compresses memory, which lowers every number.
pub(crate) fn text(samples: &[&Sample]) -> Option<String> {
    let mut one: Vec<&Sample> = samples
        .iter()
        .copied()
        .filter(|s| s.tabs.is_some_and(|t| t.views == 1))
        .filter(|s| s.system.is_some_and(|m| m.pressure == Pressure::Normal))
        .collect();
    if one.is_empty() {
        return None;
    }
    one.sort_by_key(|s| s.total_mb);
    let quiet = &one[..one.len().div_ceil(QUIET_SHARE)];

    let mut out = String::new();
    let _ = writeln!(
        out,
        "\n  against the floor, one page loaded, normal pressure ({} min, quiet is the lowest tenth)",
        one.len()
    );
    let _ = writeln!(
        out,
        "  {:<10} {:>8} {:>8} {:>8} {:>8}",
        "", "floor", "quiet", "typical", "gap"
    );
    let row = |out: &mut String, label: &str, floor: u64, quiet: u64, typical: u64| {
        let gap = quiet.cast_signed() - floor.cast_signed();
        let _ = writeln!(
            out,
            "  {label:<10} {floor:>5} MB {quiet:>5} MB {typical:>5} MB {gap:>+5} MB"
        );
    };
    for (role, floor) in FLOOR {
        let mb = |s: &&Sample| s.role(role).mb;
        row(
            &mut out,
            role.label(),
            floor,
            median(quiet.iter().map(mb)),
            median(one.iter().map(mb)),
        );
    }
    let floor = FLOOR.iter().map(|(_, mb)| mb).sum();
    row(
        &mut out,
        "total",
        floor,
        median(quiet.iter().map(|s| s.total_mb)),
        median(one.iter().map(|s| s.total_mb)),
    );
    Some(out)
}

fn median(values: impl Iterator<Item = u64>) -> u64 {
    let mut values: Vec<u64> = values.collect();
    values.sort_unstable();
    values.get(values.len() / 2).copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::tests::report;
    use crate::history::{Sites, Tabs};
    use crate::system::System;

    fn sample(views: usize, pressure: Pressure, browser: u64) -> Sample {
        let sizes = [
            (Role::Browser, browser),
            (Role::Renderer, 80),
            (Role::Gpu, 120),
            (Role::Utility, 60),
        ];
        let tabs = Tabs {
            open: 9,
            views,
            switches: 0,
        };
        let mut s = Sample::new(&report(1, &sizes), 0, Some(tabs), &Sites::new());
        s.system = Some(System {
            pressure,
            ..System::default()
        });
        s
    }

    #[test]
    fn quiet_is_the_lowest_tenth_of_one_page_minutes() {
        // Browser 100 to 199 MB over 100 quiet minutes, plus minutes that must not count.
        let mut samples: Vec<Sample> = (100..200).map(|b| sample(1, Pressure::Normal, b)).collect();
        samples.push(sample(2, Pressure::Normal, 10));
        samples.push(sample(1, Pressure::Critical, 10));
        let refs: Vec<&Sample> = samples.iter().collect();
        let text = text(&refs).unwrap_or_default();
        assert!(text.contains("(100 min,"), "{text}");
        // The lowest ten are 100 to 109, median 105. All hundred, median 150.
        assert!(
            text.contains("browser       77 MB   105 MB   150 MB   +28 MB"),
            "{text}"
        );
        assert!(text.contains("total        286 MB"), "{text}");
    }

    #[test]
    fn no_table_without_one_page_minutes() {
        let samples = [sample(3, Pressure::Normal, 150)];
        let refs: Vec<&Sample> = samples.iter().collect();
        assert!(text(&refs).is_none());
    }
}
