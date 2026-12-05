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
//! memory next to the reloads it cost. See docs/performance.md.

mod args;
mod browser;
mod day;
mod launch;
mod open;
mod run;
mod schedule;
mod summary;

use std::io::{BufRead as _, Write as _};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, bail};
use clap::Parser as _;
use serde::Serialize;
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

/// The Mac the benchmark ran on.
#[derive(Debug, Serialize)]
struct Machine {
    model: String,
    chip: String,
    memory_gb: u64,
    macos: String,
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()))
        .with_writer(std::io::stderr)
        .init();
    let args = Args::parse();
    if args.day {
        return day::run(&args);
    }
    let plan = args.plan()?;
    let pages = tandem_memstat::pages::read_pages(&plan.pages)?;
    let fixtures = args::uses_fixtures(&pages);
    let pages = if fixtures {
        args::with_port(
            &pages,
            tandem_memstat::fixtures::serve(tandem_memstat::fixtures::dir())?,
        )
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
    let _awake = keep_awake();

    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut results = Vec::new();
    let mut failures = Vec::new();
    for run in 1..=plan.runs {
        // Each round starts with a different browser, so none always runs first,
        // straight after the rest, or last, on a Mac warm from the others.
        for browser in rotated(&plan.subjects, run - 1) {
            match run::run_once(browser, run, pages, &plan.schedule, &mut out) {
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
        machine: machine(),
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

/// `items` starting at `by`, wrapping around.
fn rotated<T>(items: &[T], by: usize) -> impl Iterator<Item = &T> {
    let by = if items.is_empty() {
        0
    } else {
        by % items.len()
    };
    items[by..].iter().chain(&items[..by])
}

/// Keeps the display awake while the benchmark runs. A sleeping display hides the
/// pages, which throttles them and skews the numbers. Stops when dropped.
struct Awake(Option<std::process::Child>);

impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn keep_awake() -> Awake {
    let child = Command::new("caffeinate")
        .args(["-d", "-i", "-w"])
        .arg(std::process::id().to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Err(error) = &child {
        tracing::warn!(%error, "the display may sleep during the benchmark");
    }
    Awake(child.ok())
}

fn machine() -> Machine {
    let sysctl = |key: &str| command_output("sysctl", &["-n", key]);
    Machine {
        model: sysctl("hw.model"),
        chip: sysctl("machdep.cpu.brand_string"),
        memory_gb: sysctl("hw.memsize").parse::<u64>().map_or(0, |b| b >> 30),
        macos: command_output("sw_vers", &["-productVersion"]),
    }
}

fn command_output(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_round_starts_with_the_next_browser() {
        let all = ["tandem", "chrome", "firefox"];
        let round = |by| rotated(&all, by).copied().collect::<Vec<_>>();
        assert_eq!(round(0), ["tandem", "chrome", "firefox"]);
        assert_eq!(round(1), ["chrome", "firefox", "tandem"]);
        assert_eq!(round(3), ["tandem", "chrome", "firefox"]);
        assert!(rotated::<u8>(&[], 2).next().is_none());
    }
}
