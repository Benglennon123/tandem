//! `--day`: tandem and its variants replay the same day of browsing, sped up, in
//! the background, and the benchmark reports memory next to what it cost: tabs
//! that loaded again when the day came back to them, the wait, and back steps the
//! back/forward cache missed. So unloading and cache settings can be tuned on
//! both axes. See docs/performance.md.

mod script;

use std::io::Write as _;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, bail};
use serde::Serialize;
use tandem_memory::feel::summary::Waits;
use tandem_memory::feel::{Note, Reason};
use tandem_memory::format::megabytes;

use crate::args::Args;
use crate::browser::Kind;
use crate::run::RunResult;
use crate::schedule::Schedule;

/// What one run's tandem kept of its day: unloads, returns and steps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub(crate) struct DayFeel {
    /// Tabs unloaded, by [`Reason::index`].
    pub(crate) unloads: [u64; Reason::COUNT],
    /// Megabytes those unloads freed, by [`Reason::index`].
    pub(crate) freed_mb: [i64; Reason::COUNT],
    /// Returns to an unloaded tab, by [`Reason::index`].
    pub(crate) returns: [u64; Reason::COUNT],
    /// Each return's wait until the load ended, in milliseconds.
    pub(crate) return_ms: Vec<u64>,
    /// Each return's wait until the page committed, in milliseconds.
    pub(crate) commit_ms: Vec<u64>,
    /// Back and forward steps.
    pub(crate) steps: u64,
    /// Each step the cache missed, its wait until the load ended in milliseconds.
    pub(crate) miss_ms: Vec<u64>,
    /// Switches to a tab shown before.
    pub(crate) switches: u64,
}

/// What tandem kept of its day in `profile`'s memory history.
pub(crate) fn read(profile: &Path) -> Option<DayFeel> {
    let dir = tandem_memory::history::dir_in(profile);
    let notes = tandem_memory::history::read_notes(&dir, 0).ok()?;
    let samples = tandem_memory::history::read(&dir, 0).ok()?;
    let mut feel = DayFeel {
        switches: samples
            .iter()
            .filter_map(|s| s.tabs.map(|t| t.switches))
            .max()
            .unwrap_or(0),
        ..DayFeel::default()
    };
    for note in notes {
        match note {
            Note::Unload {
                reason,
                tabs,
                freed_mb,
                ..
            } => {
                feel.unloads[reason.index()] += tabs;
                feel.freed_mb[reason.index()] += freed_mb;
            }
            Note::Return {
                reason,
                commit_ms,
                done_ms,
                ..
            } => {
                feel.returns[reason.index()] += 1;
                feel.return_ms.push(done_ms);
                feel.commit_ms.extend(commit_ms);
            }
            Note::Step {
                cached, done_ms, ..
            } => {
                feel.steps += 1;
                if !cached {
                    feel.miss_ms.push(done_ms);
                }
            }
            Note::Relief { .. } => {}
        }
    }
    Some(feel)
}

/// One variant over its runs.
#[derive(Debug, Clone, Serialize)]
struct DaySummary {
    browser: String,
    switches: Option<String>,
    env: Vec<String>,
    runs: usize,
    /// Median over runs of each run's mean total, in bytes.
    mean: u64,
    /// Median over runs of each run's 95th percentile total, in bytes.
    p95: u64,
    /// Median over runs of each run's peak, in bytes.
    peak: u64,
    /// Per run, on average: unloads, by [`Reason::index`].
    unloads: [f64; Reason::COUNT],
    /// Per run, on average: megabytes freed, by [`Reason::index`].
    freed_mb: [f64; Reason::COUNT],
    /// Per run, on average: returns, by [`Reason::index`].
    returns: [f64; Reason::COUNT],
    /// Per run, on average: switches.
    switches_made: f64,
    /// Every run's return waits together, until the load ended.
    wait: WaitsJson,
    /// Every run's return waits together, until the page committed.
    commit: WaitsJson,
    /// Per run, on average: back and forward steps.
    steps: f64,
    /// Every run's missed steps together.
    misses: WaitsJson,
}

impl DaySummary {
    /// Steps the cache missed, per run on average.
    fn misses_per_run(&self) -> f64 {
        #[allow(clippy::cast_precision_loss)] // A few runs.
        let per = self.misses.count as f64 / self.runs.max(1) as f64;
        per
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
struct WaitsJson {
    count: usize,
    p50_ms: u64,
    p90_ms: u64,
    max_ms: u64,
}

impl From<Waits> for WaitsJson {
    fn from(w: Waits) -> Self {
        Self {
            count: w.count,
            p50_ms: w.p50,
            p90_ms: w.p90,
            max_ms: w.max,
        }
    }
}

#[derive(Debug, Serialize)]
struct DayResults<'a> {
    started: u64,
    mode: &'static str,
    hours: f64,
    scale: f64,
    seed: u64,
    squeeze_minutes: u64,
    script: &'a str,
    interval_secs: u64,
    summaries: &'a [DaySummary],
    runs: &'a [RunResult],
    failures: &'a [String],
}

/// Runs the day benchmark.
pub(crate) fn run(args: &Args) -> anyhow::Result<()> {
    let plan = args.plan()?;
    if plan.subjects.iter().any(|s| s.kind != Kind::Tandem) {
        bail!("--day runs tandem and its variants only, in the background");
    }
    if !(args.day_scale.is_finite() && args.day_scale >= 1.0) {
        bail!("--day-scale must be 1 or more");
    }
    let port = tandem_memstat::fixtures::serve(tandem_memstat::fixtures::dir())?;
    let pages =
        tandem_memstat::pages::read_pages(&tandem_memstat::fixtures::dir().join("session.txt"))?;
    let pages = crate::fixtures::with_port(&pages, port);
    let squeeze = Duration::from_secs(args.day_squeeze * 60);
    let day = script::generate(&pages, args.day_hours, args.day_seed, squeeze);
    let scripts = tempfile::Builder::new()
        .prefix("tandem-day-")
        .tempdir()
        .context("making the script dir")?;
    let path = scripts.path().join("day.txt");
    std::fs::write(&path, &day.script).context("writing the day script")?;
    let interval = plan.schedule.interval;
    let real = day.length.div_f64(args.day_scale);
    let schedule = Schedule {
        dwell: Duration::ZERO,
        steps: vec![1],
        // Two more samples after the script ends, so tandem keeps its last notes.
        hold: Duration::from_secs(real.as_secs() + 1) + interval * 2,
        idle: Vec::new(),
        interval,
    };

    let mut out = std::io::stdout().lock();
    let per_run = schedule.length() + plan.rest + Duration::from_secs(5);
    let minutes = (plan.subjects.len() * plan.runs) as u64 * per_run.as_secs() / 60 + 1;
    writeln!(
        out,
        "Replays a day of {} hours at {}x: {} tabs opened, {} switches, {} steps back. {} each, {} runs, about {minutes} min, in the background.",
        args.day_hours,
        args.day_scale,
        day.opened,
        day.switches,
        day.backs,
        plan.subjects
            .iter()
            .map(|b| b.name.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        plan.runs,
    )?;
    let _awake = crate::host::keep_awake();
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut results = Vec::new();
    let mut failures = Vec::new();
    for run in 1..=plan.runs {
        for subject in crate::host::rotated(&plan.subjects, run - 1) {
            let mut browser = subject.clone();
            browser
                .env
                .push(format!("TANDEM_BENCH_DAY={}", path.display()));
            browser
                .env
                .push(format!("TANDEM_BENCH_TIME_SCALE={}", args.day_scale));
            // A run lasts minutes, so its window stays behind the human's.
            browser.env.push("TANDEM_BENCH_BEHIND=1".to_owned());
            match crate::run::run_once(&browser, run, &pages[..1], (&schedule, false), &mut out) {
                Ok(result) => {
                    if let Some(day) = &result.day {
                        writeln!(out, "  {}", one_run(day))?;
                    }
                    results.push(result);
                }
                Err(error) => {
                    let failure = format!("{} run {run}: {error:#}", subject.name);
                    writeln!(out, "  failed: {failure}")?;
                    failures.push(failure);
                }
            }
            std::thread::sleep(plan.rest);
        }
    }

    let summaries: Vec<DaySummary> = plan
        .subjects
        .iter()
        .filter_map(|s| {
            let runs: Vec<&RunResult> = results.iter().filter(|r| r.browser == s.name).collect();
            summarize(s, &runs)
        })
        .collect();
    writeln!(out, "\n{}", table(&summaries, args.day_hours))?;
    let file = args.out.clone().unwrap_or_else(|| {
        Path::new(crate::REPO).join(format!("target/membench/day/{started}.json"))
    });
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).context("making the output dir")?;
    }
    let results_json = DayResults {
        started,
        mode: "day",
        hours: args.day_hours,
        scale: args.day_scale,
        seed: args.day_seed,
        squeeze_minutes: args.day_squeeze,
        script: &day.script,
        interval_secs: interval.as_secs(),
        summaries: &summaries,
        runs: &results,
        failures: &failures,
    };
    let writer =
        std::fs::File::create(&file).with_context(|| format!("writing {}", file.display()))?;
    serde_json::to_writer_pretty(writer, &results_json).context("writing json")?;
    writeln!(out, "Saved {}", file.display())?;
    if summaries.is_empty() {
        bail!("no run finished");
    }
    Ok(())
}

/// One line for a finished run.
fn one_run(day: &DayFeel) -> String {
    let wait = Waits::of(day.return_ms.clone());
    format!(
        "unloads {} idle, {} pressure; {} back, wait {} ms median; {} steps, {} missed",
        day.unloads[0],
        day.unloads[1],
        day.returns.iter().sum::<u64>(),
        wait.p50,
        day.steps,
        day.miss_ms.len(),
    )
}

fn summarize(subject: &crate::browser::Browser, runs: &[&RunResult]) -> Option<DaySummary> {
    if runs.is_empty() {
        return None;
    }
    let totals = |r: &RunResult| -> Vec<u64> { r.samples.iter().map(|s| s.total).collect() };
    let mean = |v: &[u64]| v.iter().sum::<u64>() / (v.len().max(1) as u64);
    let means: Vec<u64> = runs.iter().map(|r| mean(&totals(r))).collect();
    let p95s: Vec<u64> = runs.iter().map(|r| p95(&totals(r))).collect();
    let peaks: Vec<u64> = runs.iter().map(|r| r.peak()).collect();
    let feels: Vec<&DayFeel> = runs.iter().filter_map(|r| r.day.as_ref()).collect();
    #[allow(clippy::cast_precision_loss)] // A few runs.
    let n = feels.len().max(1) as f64;
    #[allow(clippy::cast_precision_loss)] // Counts in a day.
    let avg = |f: &dyn Fn(&DayFeel) -> f64| feels.iter().map(|d| f(d)).sum::<f64>() / n;
    let pool = |f: &dyn Fn(&DayFeel) -> &Vec<u64>| {
        Waits::of(feels.iter().flat_map(|d| f(d).iter().copied()).collect()).into()
    };
    #[allow(clippy::cast_precision_loss)] // Counts in a day.
    let by = |f: &dyn Fn(&DayFeel) -> [f64; Reason::COUNT]| {
        Reason::ALL.map(|r| avg(&|d| f(d)[r.index()]))
    };
    #[allow(clippy::cast_precision_loss)] // Counts in a day.
    Some(DaySummary {
        browser: subject.name.clone(),
        switches: subject.switches.clone(),
        env: subject.env.clone(),
        runs: runs.len(),
        mean: crate::summary::median(&means),
        p95: crate::summary::median(&p95s),
        peak: crate::summary::median(&peaks),
        unloads: by(&|d| d.unloads.map(|u| u as f64)),
        freed_mb: by(&|d| d.freed_mb.map(|u| u as f64)),
        returns: by(&|d| d.returns.map(|u| u as f64)),
        switches_made: avg(&|d| d.switches as f64),
        wait: pool(&|d| &d.return_ms),
        commit: pool(&|d| &d.commit_ms),
        steps: avg(&|d| d.steps as f64),
        misses: pool(&|d| &d.miss_ms),
    })
}

/// The 95th percentile of `values`.
fn p95(values: &[u64]) -> u64 {
    let mut v = values.to_vec();
    v.sort_unstable();
    v.get((v.len() * 95).div_ceil(100).saturating_sub(1))
        .copied()
        .unwrap_or(0)
}

/// The table of variants: memory, then what it cost.
fn table(summaries: &[DaySummary], hours: f64) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:<12} {:>9} {:>9} {:>10} {:>9} {:>6} {:>7} {:>8} {:>8} {:>8} {:>6} {:>7} {:>8}",
        "",
        "mean",
        "p95",
        "unloads",
        "freed",
        "back",
        "/hour",
        "commit",
        "wait",
        "p90",
        "steps",
        "missed",
        "miss"
    );
    for s in summaries {
        let back: f64 = s.returns.iter().sum();
        let per_hour = if hours > 0.0 { back / hours } else { 0.0 };
        let ms = |w: WaitsJson, v: u64| {
            if w.count == 0 {
                "-".to_owned()
            } else {
                format!("{v} ms")
            }
        };
        let _ = writeln!(
            out,
            "{:<12} {:>9} {:>9} {:>4.1}/{:<4.1} {:>6.0} MB {:>6.1} {:>7.2} {:>8} {:>8} {:>8} {:>6.1} {:>7.1} {:>8}",
            s.browser,
            megabytes(s.mean),
            megabytes(s.p95),
            s.unloads[Reason::Idle.index()],
            s.unloads[Reason::Pressure.index()],
            s.freed_mb.iter().sum::<f64>(),
            back,
            per_hour,
            ms(s.commit, s.commit.p50_ms),
            ms(s.wait, s.wait.p50_ms),
            ms(s.wait, s.wait.p90_ms),
            s.steps,
            s.misses_per_run(),
            ms(s.misses, s.misses.p50_ms),
        );
    }
    let _ = writeln!(
        out,
        "mean and p95 are the tree's total over the day. unloads are idle/pressure, back is returns to an unloaded tab, both per run. Waits pool every run."
    );
    if let Some(base) = summaries.first() {
        for s in &summaries[1..] {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_wrap)] // Bytes.
            let diff = (s.mean as i64 - base.mean as i64) as f64 / (1 << 20) as f64;
            let _ = writeln!(
                out,
                "{} against {}: {diff:+.0} MB mean, {:+.1} returns, {:+.1} missed steps per run",
                s.browser,
                base.browser,
                s.returns.iter().sum::<f64>() - base.returns.iter().sum::<f64>(),
                s.misses_per_run() - base.misses_per_run(),
            );
        }
    }
    out
}
