//! `tandem-membench`: how much memory tandem uses next to other browsers, or next
//! to variants of itself, under the same load.
//!
//! Each run starts one browser on a fresh profile, opens tabs one by one on a
//! fixed schedule, samples its process tree throughout and measures at each step,
//! then quits it. Runs alternate between browsers, so a busy Mac hits all of them
//! alike. The summary takes the median over runs. Results go to a JSON file with
//! the machine, the pages and the schedule, so a later run can be compared.
//!
//! The session compares browsers at 10, 30 and 60 tabs and at 15 and 45
//! minutes away. Its windows take focus, so the human runs it. `--quick` runs tandem and
//! its variants on six fixture pages, launched in the background. `--day` has
//! tandem and its variants replay a day of browsing in the background, and reports
//! memory next to the reloads it cost. `--everyday` has them walk through sites, then
//! leaves one page in front and tandem in the background, as it mostly runs. See docs/performance.md.

mod args;
mod day;
mod everyday;
mod run;
mod summary;

use std::io::{BufRead as _, Write as _};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, bail};
use clap::Parser as _;
use serde::Serialize;
use tandem_memstat::host::{self, Machine};
use tandem_memstat::{browser, fixtures, launch, open, schedule};
use tracing_subscriber::EnvFilter;

use crate::args::Args;
use crate::run::RunResult;
use crate::summary::Summary;

/// The repo root, for the default output path.
const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// Everything a run of the benchmark wrote, for comparing later.
#[derive(Debug, Serialize)]
struct Results<'a> {
    started: u64,
    /// `quick` or `session`.
    mode: &'static str,
    machine: Machine,
    /// Every page the run opens, in order.
    pages: &'a [String],
    /// Whether the pages are local fixtures rather than live sites.
    fixtures: bool,
    dwell_ms: u64,
    hold_secs: u64,
    /// When it measured while the browser was left alone, after the last step.
    idle_secs: Vec<u64>,
    interval_secs: u64,
    /// Where every run measures.
    marks: &'a [schedule::Mark],
    summaries: &'a [Summary],
    runs: &'a [RunResult],
    failures: &'a [String],
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()))
        .with_writer(std::io::stderr)
        .init();
    let args = Args::parse();
    fixtures::set_cacheable(args.fixtures_cacheable);
    if args.day {
        return day::run(&args);
    }
    if args.everyday {
        return everyday::run(&args);
    }
    let plan = args.plan()?;
    let pages = tandem_memstat::pages::read_pages(&plan.pages)?;
    let fixtures = fixtures::uses_fixtures(&pages);
    let pages = if fixtures {
        fixtures::with_port(&pages, fixtures::serve(fixtures::dir())?)
    } else {
        pages
    };
    let pages = &pages[..plan.schedule.tabs()];
    let marks = plan.schedule.marks();

    let mut out = std::io::stdout().lock();
    let per_run = plan.schedule.length() + plan.rest + std::time::Duration::from_secs(5);
    let minutes = (plan.subjects.len() * plan.runs) as u64 * per_run.as_secs() / 60 + 1;
    writeln!(
        out,
        "Opens {} {} pages one by one in {} on fresh profiles, {} runs each, about {minutes} min.",
        pages.len(),
        if fixtures { "fixture" } else { "live" },
        plan.subjects
            .iter()
            .map(|b| format!("{} {}", b.name, b.version))
            .collect::<Vec<_>>()
            .join(", "),
        plan.runs
    )?;
    writeln!(
        out,
        "Measures at {}.",
        marks
            .iter()
            .map(|m| m.label.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    )?;
    writeln!(
        out,
        "Windows will open and close. Leave the Mac awake and lightly used."
    )?;
    if plan.ask {
        write!(out, "Press Enter to start, or Ctrl-C to stop. ")?;
        out.flush()?;
        std::io::stdin().lock().read_line(&mut String::new())?;
    }
    let _awake = host::keep_awake();

    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut results = Vec::new();
    let mut failures = Vec::new();
    for run in 1..=plan.runs {
        // Each round starts with a different browser, so none always runs first,
        // straight after the rest, or last, on a Mac warm from the others.
        for browser in host::rotated(&plan.subjects, run - 1) {
            match run::run_once(
                browser,
                run,
                pages,
                (&plan.schedule, plan.off_screen),
                &mut out,
            ) {
                Ok(result) => results.push(result),
                Err(error) => {
                    let failure = format!("{} run {run}: {error:#}", browser.name);
                    writeln!(out, "  failed: {failure}")?;
                    failures.push(failure);
                }
            }
            std::thread::sleep(plan.rest);
        }
    }

    let summaries = summary::summarize(&plan.subjects, &results);
    writeln!(out, "\n{}", summary::table(&summaries))?;
    // Quick results stay out of target/membench/, where the website's import
    // looks for the newest session.
    let folder = if plan.quick {
        "target/membench/quick"
    } else {
        "target/membench"
    };
    let path = args
        .out
        .clone()
        .unwrap_or_else(|| Path::new(REPO).join(format!("{folder}/{started}.json")));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).context("making the output dir")?;
    }
    // Without the `..` the default path holds.
    let path = match (path.parent().map(Path::canonicalize), path.file_name()) {
        (Some(Ok(parent)), Some(name)) => parent.join(name),
        _ => path,
    };
    let file =
        std::fs::File::create(&path).with_context(|| format!("writing {}", path.display()))?;
    let results = Results {
        started,
        mode: if plan.quick { "quick" } else { "session" },
        machine: host::machine(),
        pages,
        fixtures,
        dwell_ms: u64::try_from(plan.schedule.dwell.as_millis()).unwrap_or(u64::MAX),
        hold_secs: plan.schedule.hold.as_secs(),
        idle_secs: plan
            .schedule
            .idle
            .iter()
            .map(std::time::Duration::as_secs)
            .collect(),
        interval_secs: plan.schedule.interval.as_secs(),
        marks: &marks,
        summaries: &summaries,
        runs: &results,
        failures: &failures,
    };
    serde_json::to_writer_pretty(file, &results).context("writing json")?;
    writeln!(out, "Saved {}", path.display())?;
    if summaries.is_empty() {
        bail!("no run finished");
    }
    Ok(())
}
