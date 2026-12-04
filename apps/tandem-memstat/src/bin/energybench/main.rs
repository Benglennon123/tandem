//! `tandem-energybench`: how much energy tandem uses next to other browsers, in
//! the things people leave a browser doing.
//!
//! Each run starts one browser on a fresh profile in the background, opens a
//! scenario's pages one by one, lets it settle, then reads the CPU energy, CPU
//! time and wakeups of its whole process tree over a few minutes, and quits it.
//! Runs alternate between browsers, so a busy Mac hits each alike. Results go to
//! a JSON file with the machine, so later runs compare. `--now` only reads a
//! running browser. See docs/performance.md.

mod now;
mod run;
mod scenario;
mod summary;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, bail};
use clap::Parser;
use serde::Serialize;
use tandem_memstat::browser::Browser;
use tandem_memstat::host::{self, Machine};
use tandem_memstat::{browser, fixtures};
use tracing_subscriber::EnvFilter;

use crate::run::{RunResult, Timing};
use crate::scenario::Scenario;
use crate::summary::Summary;

/// The repo root, for the default output path.
const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// Compare the energy tandem and other browsers use doing the same things.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// A browser to run: tandem, chrome, brave, edge, vivaldi, chromium, firefox,
    /// zen, or a path to an .app, such as another tandem build. Repeat for each.
    /// The first is the baseline. Defaults to tandem and chrome.
    #[arg(long = "browser", value_name = "NAME")]
    browsers: Vec<String>,
    /// A scenario: idle, background, video, scroll or news. Repeat for each.
    /// Defaults to all five.
    #[arg(long = "scenario", value_name = "NAME")]
    scenarios: Vec<String>,
    /// Runs of each scenario in each browser.
    #[arg(long, default_value_t = 3)]
    runs: usize,
    /// Minutes to measure in each run.
    #[arg(long, default_value_t = 3.0)]
    minutes: f64,
    /// Seconds to wait after the tabs open, or the window minimizes, before
    /// measuring.
    #[arg(long, default_value_t = 60)]
    settle: u64,
    /// Seconds between readings.
    #[arg(long, default_value_t = 5)]
    interval: u64,
    /// Seconds to rest between runs.
    #[arg(long, default_value_t = 10)]
    rest: u64,
    /// A live page for the news scenario in place of the fixture. Ad blocking
    /// and the network then differ between browsers, so say so with the result.
    #[arg(long)]
    news: Option<String>,
    /// The tandem bundle to run. Build it with `just bundle-shell --release`.
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/bundle/tandem-shell.app"))]
    tandem_app: PathBuf,
    /// Where to write the results. Defaults to target/energybench/<time>.json.
    #[arg(long)]
    out: Option<PathBuf>,
    /// Only read the running browser named by --app for this many seconds, and
    /// print its energy by role. Starts nothing.
    #[arg(long, value_name = "SECS")]
    now: Option<u64>,
    /// The main executable `--now` reads, such as `Google Chrome`.
    #[arg(long, default_value = "tandem-shell")]
    app: String,
    /// Processes to list, most energy first, with --now.
    #[arg(long, default_value_t = 8)]
    processes: usize,
}

/// Everything a run of the benchmark wrote, for comparing later.
#[derive(Debug, Serialize)]
struct Results<'a> {
    started: u64,
    machine: Machine,
    scenarios: &'a [Scenario],
    timing: Timing,
    window: (u32, u32),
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
    if let Some(secs) = args.now {
        return now::print(&args.app, secs, args.processes);
    }
    if args.runs == 0 || args.minutes <= 0.0 || args.interval == 0 {
        bail!("--runs, --minutes and --interval must be above zero");
    }
    let names: Vec<&str> = if args.scenarios.is_empty() {
        scenario::NAMES.to_vec()
    } else {
        args.scenarios.iter().map(String::as_str).collect()
    };
    let scenarios = names
        .iter()
        .map(|n| scenario::scenario(n, args.news.as_deref()))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let specs: Vec<String> = if args.browsers.is_empty() {
        vec!["tandem".into(), "chrome".into()]
    } else {
        args.browsers.clone()
    };
    let browsers = specs
        .iter()
        .map(|s| Browser::resolve(s, &args.tandem_app))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let timing = Timing {
        settle: Duration::from_secs(args.settle),
        measure: Duration::from_secs_f64(args.minutes * 60.0),
        interval: Duration::from_secs(args.interval),
    };
    let port = if scenarios.iter().any(scenario::uses_fixtures) {
        Some(fixtures::serve(fixtures::dir())?)
    } else {
        None
    };

    let mut out = std::io::stdout().lock();
    let per_run = timing.settle + timing.measure + Duration::from_secs(args.rest + 45);
    let total = per_run.as_secs() * (scenarios.len() * browsers.len() * args.runs) as u64 / 60;
    writeln!(
        out,
        "Measures {} in {} on fresh profiles, {} runs each, about {total} min.",
        names.join(", "),
        browsers
            .iter()
            .map(|b| format!("{} {}", b.name, b.version))
            .collect::<Vec<_>>()
            .join(", "),
        args.runs
    )?;
    writeln!(
        out,
        "Windows open in the background and close. Leave the Mac awake, on power, and lightly used."
    )?;
    let _awake = host::keep_awake();
    let machine = host::machine();
    if machine.on_battery {
        writeln!(out, "On battery: clocks and energy differ from on power.")?;
    }

    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut results = Vec::new();
    let mut failures = Vec::new();
    for scenario in &scenarios {
        writeln!(out, "\n{}: {}", scenario.name, scenario.about)?;
        let urls = match port {
            Some(port) => fixtures::with_port(&scenario.pages, port),
            None => scenario.pages.clone(),
        };
        for run in 1..=args.runs {
            for browser in host::rotated(&browsers, run - 1) {
                match run::run_once(browser, scenario, &urls, run, timing, &mut out) {
                    Ok(result) => results.push(result),
                    Err(error) => {
                        let failure =
                            format!("{} {} run {run}: {error:#}", browser.name, scenario.name);
                        writeln!(out, "  failed: {failure}")?;
                        failures.push(failure);
                    }
                }
                std::thread::sleep(Duration::from_secs(args.rest));
            }
        }
    }

    let browser_names: Vec<String> = browsers.iter().map(|b| b.name.clone()).collect();
    let summaries = summary::summarize(&names, &browser_names, &results);
    writeln!(out, "{}", summary::table(&summaries))?;
    let path = args
        .out
        .clone()
        .unwrap_or_else(|| Path::new(REPO).join(format!("target/energybench/{started}.json")));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).context("making the output dir")?;
    }
    let path = match (path.parent().map(Path::canonicalize), path.file_name()) {
        (Some(Ok(parent)), Some(name)) => parent.join(name),
        _ => path,
    };
    let file =
        std::fs::File::create(&path).with_context(|| format!("writing {}", path.display()))?;
    let results = Results {
        started,
        machine,
        scenarios: &scenarios,
        timing,
        window: browser::WINDOW,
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
