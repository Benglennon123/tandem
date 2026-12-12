//! The page loads part of the report: where load time went, by phase, and the
//! sites slowest to first paint.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::load::{LoadKind, LoadTally, Phase};

/// Sites listed, slowest first.
const SITES_SHOWN: usize = 12;

/// Page loads and where their time went.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadRow {
    /// Documents that reported a load.
    pub count: u64,
    /// By how they came to load.
    pub kinds: Vec<(LoadKind, u64)>,
    /// Responses from the HTTP cache.
    pub cached: u64,
    /// Each phase across every site, in the order a load runs.
    pub phases: Vec<PhaseRow>,
    /// Sites, slowest first paint first.
    pub sites: Vec<LoadSiteRow>,
}

/// One phase's times.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseRow {
    /// The phase.
    pub phase: Phase,
    /// Loads that timed it.
    pub count: u64,
    /// Median, in milliseconds.
    pub p50_ms: u64,
    /// 90th percentile.
    pub p90_ms: u64,
    /// Largest.
    pub max_ms: u64,
}

/// One site's loads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadSiteRow {
    /// The registrable domain.
    pub site: String,
    /// Loads.
    pub loads: u64,
    /// The 75th percentile of first paint, as field data reports it. 0 if none.
    pub first_paint_p75_ms: u64,
    /// The 75th percentile of server time.
    pub server_p75_ms: u64,
    /// The 75th percentile of render time, first byte to first paint.
    pub render_p75_ms: u64,
}

impl LoadRow {
    /// The row for loads kept by site.
    pub(super) fn of(by_site: &BTreeMap<String, LoadTally>) -> LoadRow {
        let mut all = LoadTally::default();
        for t in by_site.values() {
            all.merge(t);
        }
        let p75 = |t: &LoadTally, phase| t.phases.get(&phase).map_or(0, |h| h.percentile_ms(75));
        let mut sites: Vec<LoadSiteRow> = by_site
            .iter()
            .map(|(site, t)| LoadSiteRow {
                site: site.clone(),
                loads: t.count,
                first_paint_p75_ms: p75(t, Phase::FirstPaint),
                server_p75_ms: p75(t, Phase::Server),
                render_p75_ms: p75(t, Phase::Render),
            })
            .collect();
        sites.sort_by(|a, b| {
            b.first_paint_p75_ms
                .cmp(&a.first_paint_p75_ms)
                .then_with(|| a.site.cmp(&b.site))
        });
        LoadRow {
            count: all.count,
            kinds: all.kinds.into_iter().collect(),
            cached: all.cached,
            phases: Phase::ALL
                .iter()
                .filter_map(|p| all.phases.get(p).map(|h| (p, h)))
                .map(|(&phase, h)| PhaseRow {
                    phase,
                    count: h.count,
                    p50_ms: h.percentile_ms(50),
                    p90_ms: h.percentile_ms(90),
                    max_ms: h.max_us / 1000,
                })
                .collect(),
            sites,
        }
    }

    /// Writes the loads section, if any loaded.
    pub(super) fn render(&self, out: &mut String) {
        if self.count == 0 {
            return;
        }
        let kinds: Vec<String> = self
            .kinds
            .iter()
            .filter(|(k, _)| *k != LoadKind::Navigate)
            .map(|(k, n)| format!("{n} {}", k.name()))
            .collect();
        let mut head = format!("\npage loads: {}", self.count);
        for part in kinds {
            head.push_str(", ");
            head.push_str(&part);
        }
        let _ = writeln!(out, "{head}, {} from cache", self.cached);
        let _ = writeln!(out, "phase           count  p50 ms  p90 ms  max ms");
        for r in &self.phases {
            let _ = writeln!(
                out,
                "{:<14} {:>6}  {:>6}  {:>6}  {:>6}",
                r.phase.name(),
                r.count,
                r.p50_ms,
                r.p90_ms,
                r.max_ms
            );
        }
        let _ = writeln!(
            out,
            "\nsite                          loads  first paint p75  server p75  render p75"
        );
        for r in self.sites.iter().take(SITES_SHOWN) {
            let _ = writeln!(
                out,
                "{:<29} {:>5}  {:>15}  {:>10}  {:>10}",
                r.site, r.loads, r.first_paint_p75_ms, r.server_p75_ms, r.render_p75_ms
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::PageLoad;

    fn load(kind: LoadKind, first_paint: u32, server: u32) -> PageLoad {
        let mut l = PageLoad {
            kind,
            ..PageLoad::default()
        };
        l.phases.insert(Phase::FirstPaint, first_paint);
        l.phases.insert(Phase::Server, server);
        l
    }

    #[test]
    fn sites_sort_by_first_paint_and_phases_by_order() {
        let mut by_site: BTreeMap<String, LoadTally> = BTreeMap::new();
        by_site
            .entry("fast.com".into())
            .or_default()
            .record(&load(LoadKind::Navigate, 200, 40));
        by_site
            .entry("slow.com".into())
            .or_default()
            .record(&load(LoadKind::Reload, 2400, 900));
        let row = LoadRow::of(&by_site);
        assert_eq!(row.count, 2);
        assert_eq!(row.sites[0].site, "slow.com");
        assert!(row.sites[0].server_p75_ms >= 870);
        let phases: Vec<Phase> = row.phases.iter().map(|p| p.phase).collect();
        assert_eq!(phases, vec![Phase::Server, Phase::FirstPaint]);
        let mut text = String::new();
        row.render(&mut text);
        assert!(
            text.contains("page loads: 2, 1 reload, 0 from cache"),
            "{text}"
        );
        assert!(text.contains("slow.com"), "{text}");
    }

    #[test]
    fn no_loads_writes_nothing() {
        let mut text = String::new();
        LoadRow::default().render(&mut text);
        assert!(text.is_empty());
    }
}
