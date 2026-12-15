//! What a stretch of memory history says: typical and worst sizes by role, how
//! they moved over time, how far they sit above the floor, which sessions grew, the largest processes seen, the
//! sites whose renderers were largest, and what the savings cost in reloads.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::Sample;
use crate::feel::Note;
use crate::feel::summary::Feel;
use crate::report::Role;

/// At most this many rows in the over-time table. Longer spans get wider buckets.
const ROWS: u64 = 24;

const HOUR: u64 = 3600;

/// A text summary of `samples`, one section per app, with what `notes` say the
/// app's memory savings cost. `now` labels times as ago.
pub fn summary(samples: &[Sample], notes: &[Note], now: u64) -> String {
    let mut apps: BTreeMap<&str, Vec<&Sample>> = BTreeMap::new();
    for sample in samples {
        apps.entry(&sample.app).or_default().push(sample);
    }
    let mut out = String::new();
    for (i, (app, samples)) in apps.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        app_summary(&mut out, app, samples, now);
        let notes: Vec<&Note> = notes
            .iter()
            .filter(|n| samples.iter().any(|s| s.pid == note_pid(n)))
            .collect();
        let feel = Feel::of(samples, &notes);
        if samples.iter().any(|s| s.system.is_some()) || !notes.is_empty() {
            out.push_str(&feel.text());
        }
    }
    out
}

fn note_pid(note: &Note) -> i32 {
    match note {
        Note::Unload { pid, .. }
        | Note::Return { pid, .. }
        | Note::Step { pid, .. }
        | Note::Relief { pid, .. } => *pid,
    }
}

fn app_summary(out: &mut String, app: &str, samples: &[&Sample], now: u64) {
    let (Some(first), Some(last)) = (samples.first(), samples.last()) else {
        return;
    };
    let sessions = sessions(samples);
    let _ = writeln!(
        out,
        "{app}  {} samples over {}, {} session{}",
        samples.len(),
        span(last.at - first.at),
        sessions.len(),
        if sessions.len() == 1 { "" } else { "s" }
    );

    let _ = writeln!(
        out,
        "  {:<10} {:>8} {:>8} {:>8} {:>6}",
        "", "median", "p95", "max", "procs"
    );
    let row = |out: &mut String, label: &str, values: Vec<u64>, counts: Vec<u64>| {
        let s = Stats::of(values);
        let procs = Stats::of(counts).median;
        let _ = writeln!(
            out,
            "  {label:<10} {:>5} MB {:>5} MB {:>5} MB {procs:>6}",
            s.median, s.p95, s.max
        );
    };
    let total = samples.iter().map(|s| s.total_mb).collect();
    let all = samples
        .iter()
        .map(|s| s.roles.values().map(|r| r.count as u64).sum())
        .collect();
    row(out, "total", total, all);
    for role in Role::ALL {
        if samples.iter().all(|s| s.role(role).count == 0) {
            continue;
        }
        let mb = samples.iter().map(|s| s.role(role).mb).collect();
        let count = samples.iter().map(|s| s.role(role).count as u64).collect();
        row(out, role.label(), mb, count);
    }

    let tabbed: Vec<_> = samples.iter().filter_map(|s| Some((s, s.tabs?))).collect();
    if !tabbed.is_empty() {
        let open = Stats::of(tabbed.iter().map(|(_, t)| t.open as u64).collect());
        let views = Stats::of(tabbed.iter().map(|(_, t)| t.views as u64).collect());
        let per_view = Stats::of(
            tabbed
                .iter()
                .filter(|(_, t)| t.views > 0)
                .map(|(s, t)| s.role(Role::Renderer).mb / t.views as u64)
                .collect(),
        );
        let _ = writeln!(
            out,
            "  tabs: {} open, {} loaded (medians), {} MB of renderer per loaded tab",
            open.median, views.median, per_view.median
        );
    }
    if let Some(floor) = super::floor::text(samples) {
        out.push_str(&floor);
    }

    over_time(out, samples, now);
    session_table(out, &sessions, now);
    largest(out, samples);
    by_site(out, samples);
}

fn over_time(out: &mut String, samples: &[&Sample], now: u64) {
    let (Some(first), Some(last)) = (samples.first(), samples.last()) else {
        return;
    };
    let bucket = ((last.at - first.at) / ROWS).div_ceil(HOUR).max(1) * HOUR;
    let mut buckets: BTreeMap<u64, Vec<&Sample>> = BTreeMap::new();
    for sample in samples {
        buckets.entry(sample.at / bucket).or_default().push(sample);
    }
    let _ = writeln!(
        out,
        "\n  over time, medians per {}, ago is the last sample",
        span(bucket)
    );
    let _ = writeln!(
        out,
        "  {:>8} {:>8} {:>8} {:>5} {:>8} {:>8} {:>5}",
        "ago", "total", "renderer", "procs", "gpu", "browser", "tabs"
    );
    for (key, group) in buckets {
        let med =
            |f: &dyn Fn(&Sample) -> u64| Stats::of(group.iter().map(|s| f(s)).collect()).median;
        let tabs = if group.iter().any(|s| s.tabs.is_some()) {
            med(&|s| s.tabs.map_or(0, |t| t.open as u64)).to_string()
        } else {
            "-".to_owned()
        };
        let _ = writeln!(
            out,
            "  {:>8} {:>5} MB {:>5} MB {:>5} {:>5} MB {:>5} MB {tabs:>5}",
            ago(now.saturating_sub(group.last().map_or(key * bucket, |s| s.at))),
            med(&|s| s.total_mb),
            med(&|s| s.role(Role::Renderer).mb),
            med(&|s| s.role(Role::Renderer).count as u64),
            med(&|s| s.role(Role::Gpu).mb),
            med(&|s| s.role(Role::Browser).mb),
        );
    }
}

/// Samples split by root process, in order of their first sample.
fn sessions<'a>(samples: &[&'a Sample]) -> Vec<Vec<&'a Sample>> {
    let mut sessions: Vec<Vec<&Sample>> = Vec::new();
    for &sample in samples {
        match sessions.iter_mut().find(|s| s[0].pid == sample.pid) {
            Some(session) => session.push(sample),
            None => sessions.push(vec![sample]),
        }
    }
    sessions
}

fn session_table(out: &mut String, sessions: &[Vec<&Sample>], now: u64) {
    let _ = writeln!(out, "\n  sessions, growth is the trend of the total");
    let _ = writeln!(
        out,
        "  {:>7} {:>8} {:>8} {:>8} {:>8} {:>8} {:>10}",
        "pid", "started", "lasted", "first", "last", "max", "growth"
    );
    for session in sessions {
        let (Some(first), Some(last)) = (session.first(), session.last()) else {
            continue;
        };
        let max = session.iter().map(|s| s.total_mb).max().unwrap_or(0);
        let growth = slope(session).map_or_else(|| "-".to_owned(), |g| format!("{g:+.0} MB/h"));
        let _ = writeln!(
            out,
            "  {:>7} {:>8} {:>8} {:>5} MB {:>5} MB {:>5} MB {growth:>10}",
            first.pid,
            ago(now.saturating_sub(first.at)),
            span(last.at - first.at),
            first.total_mb,
            last.total_mb,
            max
        );
    }
}

/// The least squares slope of the total, in MB per hour. None for under an hour,
/// which is too short to tell growth from noise.
#[allow(clippy::cast_precision_loss)] // Seconds and megabytes far below 2^52.
fn slope(session: &[&Sample]) -> Option<f64> {
    let first = session.first()?.at;
    if session.last()?.at - first < HOUR {
        return None;
    }
    let n = session.len() as f64;
    let xs: Vec<f64> = session
        .iter()
        .map(|s| (s.at - first) as f64 / HOUR as f64)
        .collect();
    let ys: Vec<f64> = session.iter().map(|s| s.total_mb as f64).collect();
    let mx = xs.iter().sum::<f64>() / n;
    let my = ys.iter().sum::<f64>() / n;
    let cov: f64 = xs.iter().zip(&ys).map(|(x, y)| (x - mx) * (y - my)).sum();
    let var: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
    (var > 0.0).then(|| cov / var)
}

/// The processes with the highest peaks, one row per process.
fn largest(out: &mut String, samples: &[&Sample]) {
    let mut seen: BTreeMap<(i32, i32), (&super::TopProcess, u64, String)> = BTreeMap::new();
    for sample in samples {
        for p in &sample.top {
            let entry = seen
                .entry((sample.pid, p.pid))
                .or_insert((p, 0, String::new()));
            entry.0 = p;
            entry.1 = entry.1.max(p.mb);
            let hosts = p.hosts();
            if !hosts.is_empty() {
                entry.2 = hosts;
            }
        }
    }
    let mut rows: Vec<_> = seen.into_values().collect();
    rows.sort_by_key(|(p, _, _)| std::cmp::Reverse(p.peak_mb));
    let _ = writeln!(
        out,
        "\n  largest processes seen, by peak, with the sites last seen"
    );
    let _ = writeln!(
        out,
        "  {:>7}  {:<20} {:>8} {:>8} {:>8}  sites",
        "pid", "role", "peak", "high", "last"
    );
    for (p, high, hosts) in rows.into_iter().take(8) {
        let role = match &p.service {
            Some(service) => format!("{} ({service})", p.role.label()),
            None => p.role.label().to_owned(),
        };
        let _ = writeln!(
            out,
            "  {:>7}  {role:<20} {:>5} MB {high:>5} MB {:>5} MB  {}",
            p.pid,
            p.peak_mb,
            p.mb,
            clip(&hosts)
        );
    }
}

/// Renderers by the sites they host, largest first. A renderer with two sites
/// counts once, under both together. Only the largest processes of each sample
/// are kept, so small sites do not show.
fn by_site(out: &mut String, samples: &[&Sample]) {
    let mut sites: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    for sample in samples {
        for p in sample.top.iter().filter(|p| p.role == Role::Renderer) {
            let hosts = p.hosts();
            if !hosts.is_empty() {
                sites.entry(hosts).or_default().push(p.mb);
            }
        }
    }
    if sites.is_empty() {
        return;
    }
    let mut rows: Vec<_> = sites
        .into_iter()
        .map(|(hosts, mb)| (hosts, mb.len(), Stats::of(mb)))
        .collect();
    rows.sort_by_key(|(_, _, s)| std::cmp::Reverse(s.max));
    let _ = writeln!(
        out,
        "\n  largest renderers by site, over samples where they were in the top"
    );
    let _ = writeln!(
        out,
        "  {:<32} {:>8} {:>8} {:>8}",
        "sites", "median", "max", "samples"
    );
    for (hosts, n, s) in rows.into_iter().take(12) {
        let _ = writeln!(
            out,
            "  {:<32} {:>5} MB {:>5} MB {n:>8}",
            clip(&hosts),
            s.median,
            s.max
        );
    }
}

/// `text` cut to fit a 32 character column.
fn clip(text: &str) -> String {
    if text.chars().count() <= 32 {
        return text.to_owned();
    }
    let cut: String = text.chars().take(31).collect();
    format!("{cut}…")
}

struct Stats {
    median: u64,
    p95: u64,
    max: u64,
}

impl Stats {
    fn of(mut values: Vec<u64>) -> Stats {
        values.sort_unstable();
        let at = |q: usize| {
            values
                .get((values.len().saturating_sub(1)) * q / 100)
                .copied()
                .unwrap_or(0)
        };
        Stats {
            median: at(50),
            p95: at(95),
            max: values.last().copied().unwrap_or(0),
        }
    }
}

fn span(secs: u64) -> String {
    if secs < HOUR {
        format!("{} min", secs / 60)
    } else if secs < 48 * HOUR {
        format!("{:.1} h", secs as f64 / HOUR as f64)
    } else {
        format!("{:.1} d", secs as f64 / (24 * HOUR) as f64)
    }
}

fn ago(secs: u64) -> String {
    if secs < HOUR {
        format!("{}m", secs / 60)
    } else if secs < 48 * HOUR {
        format!("{}h", secs / HOUR)
    } else {
        format!("{}d", secs / (24 * HOUR))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::tests::report;
    use crate::history::{Sample, Sites, Tabs};

    fn at(pid: i32, at: u64, renderer: u64) -> Sample {
        let sizes = [
            (Role::Browser, 200),
            (Role::Renderer, renderer),
            (Role::Gpu, 100),
        ];
        Sample::new(
            &report(pid, &sizes),
            at,
            Some(Tabs {
                open: 10,
                views: 2,
                switches: 0,
            }),
            &Sites::new(),
        )
    }

    #[test]
    fn stats_pick_from_sorted_values() {
        let s = Stats::of((1..=100).rev().collect());
        assert_eq!((s.median, s.p95, s.max), (50, 95, 100));
        let empty = Stats::of(Vec::new());
        assert_eq!((empty.median, empty.max), (0, 0));
    }

    #[test]
    fn a_growing_session_shows_its_slope() {
        // 100 MB more renderer every hour, sampled each minute for three hours.
        let samples: Vec<Sample> = (0..=180)
            .map(|m| at(7, m * 60, 300 + m * 100 / 60))
            .collect();
        let refs: Vec<&Sample> = samples.iter().collect();
        let g = slope(&refs).unwrap_or(0.0);
        assert!((g - 100.0).abs() < 1.0, "{g}");
        let text = summary(&samples, &[], 180 * 60);
        assert!(
            text.contains("tandem-shell  181 samples over 3.0 h, 1 session"),
            "{text}"
        );
        assert!(text.contains("+100 MB/h"), "{text}");
        assert!(text.contains("225 MB of renderer per loaded tab"), "{text}");
    }

    #[test]
    fn renderers_show_their_sites() {
        let mut big = at(7, 0, 900);
        let mut small = at(7, 60, 400);
        for (sample, site) in [(&mut big, "github.com"), (&mut small, "github.com")] {
            for p in sample.top.iter_mut().filter(|p| p.role == Role::Renderer) {
                p.sites = vec![site.to_owned()];
            }
        }
        let mut framed = at(7, 120, 300);
        for p in framed.top.iter_mut().filter(|p| p.role == Role::Renderer) {
            p.frames = vec!["youtube.com".to_owned()];
        }
        let text = summary(&[big, small, framed], &[], 180);
        assert!(text.contains("largest renderers by site"), "{text}");
        let row = |site: &str| text.lines().rfind(|l| l.trim_start().starts_with(site));
        let github = row("github.com").unwrap_or_default();
        assert!(github.contains("900 MB"), "{text}");
        assert!(github.trim_end().ends_with('2'), "{text}");
        assert!(row("frames youtube.com").is_some(), "{text}");
        assert_eq!(clip(&"a".repeat(40)).chars().count(), 32);
    }

    #[test]
    fn sessions_split_by_root() {
        let samples = [at(1, 0, 100), at(2, 60, 100), at(1, 120, 100)];
        let refs: Vec<&Sample> = samples.iter().collect();
        let split = sessions(&refs);
        assert_eq!(split.iter().map(Vec::len).collect::<Vec<_>>(), [2, 1]);
        assert!(slope(&split[0]).is_none());
    }
}
