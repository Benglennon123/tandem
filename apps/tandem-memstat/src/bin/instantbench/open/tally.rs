//! The open benchmark summed up per browser: each kind of visit's times, each
//! site's, and where the traced visits' wait went. Prints hosts, never a full
//! address.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;

use super::{Kind, Visit};
use crate::record::Served;
use crate::summary::{median, percentile};

/// One kind of visit, summed up.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct KindTally {
    /// Which visit.
    pub(crate) kind: Kind,
    /// Visits timed, and of those the ones with no paint.
    pub(crate) n: usize,
    pub(crate) failed: usize,
    /// Visits that hit the cap before they settled.
    pub(crate) capped: usize,
    /// Median and 95th percentile to the largest paint, in ms.
    pub(crate) lcp_p50: Option<f64>,
    pub(crate) lcp_p95: Option<f64>,
    /// Median to the first paint and to settled, in ms.
    pub(crate) fcp_p50: Option<f64>,
    pub(crate) settled_p50: Option<f64>,
    /// Mean long-task time over 50 ms each, to settled.
    pub(crate) blocking_mean: Option<f64>,
    /// How the pages were served.
    pub(crate) served: BTreeMap<Served, usize>,
}

/// One site's medians, per kind of visit, in [`Kind::ALL`] order.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct SiteRow {
    /// The site.
    pub(crate) site: String,
    /// To the largest paint.
    pub(crate) lcp: [Option<f64>; 3],
    /// To settled.
    pub(crate) settled: [Option<f64>; 3],
}

/// Where one kind of visit's wait went, over its traced visits.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct WhereTally {
    /// Which visit.
    pub(crate) kind: Kind,
    /// Visits broken down.
    pub(crate) visits: usize,
    /// The median window, navigation to largest paint, in ms.
    pub(crate) window_p50: Option<f64>,
    /// Each part: its share of all the visits' time together, and its median
    /// in ms.
    pub(crate) parts: Vec<(String, f64, f64)>,
}

/// One browser's open benchmark.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Tally {
    /// Each kind of visit.
    pub(crate) kinds: Vec<KindTally>,
    /// Each site.
    pub(crate) sites: Vec<SiteRow>,
    /// Where the wait went, if traced.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) wait: Vec<WhereTally>,
    /// Back visits the back/forward cache missed, by Chromium's reason.
    pub(crate) not_cached: Vec<(String, usize)>,
    /// Requests the replay answered, and of those the ones it lacked.
    pub(crate) requests: usize,
    pub(crate) missed: usize,
    /// Traced return visits in a fresh renderer, of those checked.
    pub(crate) fresh_renderer: (usize, usize),
}

/// Sums up `visits`, or `None` if there are none.
pub(crate) fn tally<'a>(visits: impl IntoIterator<Item = &'a Visit>) -> Option<Tally> {
    let visits: Vec<&Visit> = visits.into_iter().collect();
    if visits.is_empty() {
        return None;
    }
    let kinds = Kind::ALL
        .iter()
        .filter_map(|&kind| {
            let mine: Vec<&&Visit> = visits.iter().filter(|v| v.kind == kind).collect();
            if mine.is_empty() {
                return None;
            }
            let pick = |f: fn(&Visit) -> Option<f64>| -> Vec<f64> {
                mine.iter().filter_map(|v| f(v)).collect()
            };
            let mut lcp = pick(|v| v.times.lcp_ms);
            lcp.sort_by(f64::total_cmp);
            let blocking = pick(|v| v.times.lcp_ms.map(|_| v.times.blocking_ms));
            let mut served = BTreeMap::new();
            for s in mine.iter().filter_map(|v| v.times.served) {
                *served.entry(s).or_default() += 1;
            }
            Some(KindTally {
                kind,
                n: mine.len(),
                failed: mine.iter().filter(|v| v.times.lcp_ms.is_none()).count(),
                capped: mine.iter().filter(|v| v.times.capped).count(),
                lcp_p50: median(lcp.clone()),
                lcp_p95: percentile(&lcp, 0.95),
                fcp_p50: median(pick(|v| v.times.fcp_ms)),
                settled_p50: median(pick(|v| v.times.settled_ms)),
                blocking_mean: (!blocking.is_empty())
                    .then(|| blocking.iter().sum::<f64>() / blocking.len() as f64),
                served,
            })
        })
        .collect();
    let mut names: Vec<&str> = Vec::new();
    for v in &visits {
        if !names.contains(&v.site.as_str()) {
            names.push(&v.site);
        }
    }
    let sites = names
        .into_iter()
        .map(|site| {
            let of = |kind: Kind, f: fn(&Visit) -> Option<f64>| {
                median(
                    visits
                        .iter()
                        .filter(|v| v.site == site && v.kind == kind)
                        .filter_map(|v| f(v))
                        .collect(),
                )
            };
            SiteRow {
                site: site.to_owned(),
                lcp: Kind::ALL.map(|k| of(k, |v| v.times.lcp_ms)),
                settled: Kind::ALL.map(|k| of(k, |v| v.times.settled_ms)),
            }
        })
        .collect();
    let wait = Kind::ALL
        .iter()
        .filter_map(|&kind| {
            let traced: Vec<&super::Breakdown> = visits
                .iter()
                .filter(|v| v.kind == kind)
                .filter_map(|v| v.breakdown.as_ref())
                .collect();
            let first = traced.first()?;
            let total: f64 = traced.iter().map(|b| b.window_ms).sum();
            let parts = first
                .parts()
                .iter()
                .enumerate()
                .map(|(i, (name, _))| {
                    let each: Vec<f64> = traced.iter().map(|b| b.parts()[i].1).collect();
                    let share = if total > 0.0 {
                        each.iter().sum::<f64>() / total
                    } else {
                        0.0
                    };
                    ((*name).to_owned(), share, median(each).unwrap_or_default())
                })
                .collect();
            Some(WhereTally {
                kind,
                visits: traced.len(),
                window_p50: median(traced.iter().map(|b| b.window_ms).collect()),
                parts,
            })
        })
        .collect();
    let mut not_cached: BTreeMap<String, usize> = BTreeMap::new();
    for reason in visits.iter().flat_map(|v| &v.not_cached) {
        *not_cached.entry(reason.clone()).or_default() += 1;
    }
    let mut not_cached: Vec<(String, usize)> = not_cached.into_iter().collect();
    not_cached.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let checked: Vec<bool> = visits.iter().filter_map(|v| v.fresh_renderer).collect();
    Some(Tally {
        kinds,
        sites,
        wait,
        not_cached,
        requests: visits.iter().map(|v| v.requests).sum(),
        missed: visits.iter().map(|v| v.missed).sum(),
        fresh_renderer: (checked.iter().filter(|f| **f).count(), checked.len()),
    })
}

fn ms(v: Option<f64>) -> String {
    v.map_or_else(|| "-".into(), |v| format!("{v:.0}"))
}

/// The tally as short tables.
pub(crate) fn render(label: &str, t: &Tally) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{label}\n  {:<8}{:>5}{:>7}{:>9}{:>7}{:>7}{:>9}{:>9}  served",
        "visit", "n", "failed", "LCP p50", "p95", "FCP", "settled", "blocking"
    );
    for k in &t.kinds {
        let served: Vec<String> = k
            .served
            .iter()
            .map(|(s, n)| format!("{} {n}", s.label()))
            .collect();
        let _ = writeln!(
            out,
            "  {:<8}{:>5}{:>7}{:>9}{:>7}{:>7}{:>9}{:>9}  {}",
            k.kind.label(),
            k.n,
            k.failed,
            ms(k.lcp_p50),
            ms(k.lcp_p95),
            ms(k.fcp_p50),
            ms(k.settled_p50),
            ms(k.blocking_mean),
            served.join(", ")
        );
    }
    let _ = writeln!(
        out,
        "  {:<22}{:>8}{:>8}{:>8}   settled: cold, back, return",
        "LCP p50 by site", "cold", "back", "return"
    );
    for s in &t.sites {
        let _ = writeln!(
            out,
            "  {:<22}{:>8}{:>8}{:>8}   {}, {}, {}",
            s.site,
            ms(s.lcp[0]),
            ms(s.lcp[1]),
            ms(s.lcp[2]),
            ms(s.settled[0]),
            ms(s.settled[1]),
            ms(s.settled[2])
        );
    }
    for w in &t.wait {
        let _ = writeln!(
            out,
            "  where the {} wait went, {} traced visits, window p50 {} ms: share of all (median ms)",
            w.kind.label(),
            w.visits,
            ms(w.window_p50)
        );
        let parts: Vec<String> = w
            .parts
            .iter()
            .map(|(name, share, p50)| format!("{name} {:.0}% ({p50:.0})", share * 100.0))
            .collect();
        for line in parts.chunks(5) {
            let _ = writeln!(out, "    {}", line.join(", "));
        }
    }
    if !t.not_cached.is_empty() {
        let reasons: Vec<String> = t
            .not_cached
            .iter()
            .take(6)
            .map(|(r, n)| format!("{r} {n}"))
            .collect();
        let _ = writeln!(out, "  back not from the cache: {}", reasons.join(", "));
    }
    if t.fresh_renderer.1 > 0 {
        let _ = writeln!(
            out,
            "  return visits in a fresh renderer: {} of {}",
            t.fresh_renderer.0, t.fresh_renderer.1
        );
    }
    if t.requests > 0 {
        let _ = writeln!(
            out,
            "  replay: {} requests, {} not in the recording ({:.1}%)",
            t.requests,
            t.missed,
            100.0 * t.missed as f64 / t.requests as f64
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::visit::Times;
    use super::*;

    fn visit(site: &str, kind: Kind, lcp: Option<f64>) -> Visit {
        Visit {
            site: site.into(),
            kind,
            times: Times {
                lcp_ms: lcp,
                settled_ms: lcp.map(|l| l + 500.0),
                served: Some(Served::Warm),
                ..Times::default()
            },
            landed: None,
            not_cached: Vec::new(),
            document: None,
            requests: 10,
            missed: 1,
            fresh_renderer: None,
            breakdown: None,
            error: None,
        }
    }

    #[test]
    fn kinds_and_sites_take_medians() -> anyhow::Result<()> {
        let visits = [
            visit("a.org", Kind::Cold, Some(1000.0)),
            visit("a.org", Kind::Return, Some(400.0)),
            visit("b.org", Kind::Cold, Some(2000.0)),
            visit("b.org", Kind::Return, None),
        ];
        let t = tally(&visits).ok_or_else(|| anyhow::anyhow!("no tally"))?;
        assert_eq!(t.kinds.len(), 2);
        assert_eq!(t.kinds[0].lcp_p50, Some(1500.0));
        assert_eq!(t.kinds[1].failed, 1);
        assert_eq!(t.sites[0].lcp, [Some(1000.0), None, Some(400.0)]);
        assert_eq!(t.sites[1].settled[0], Some(2500.0));
        assert_eq!((t.requests, t.missed), (40, 4));
        let text = render("tandem", &t);
        assert!(text.contains("a.org") && !text.contains("https://"));
        assert!(tally(&[] as &[Visit]).is_none());
        Ok(())
    }
}
