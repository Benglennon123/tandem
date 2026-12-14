//! `tandem-scrollbench`: how smoothly tandem scrolls next to other browsers, on a
//! 120 Hz ProMotion display or any other.
//!
//! Each run starts one browser on a fresh profile with its window on screen, in
//! the background, and opens the probe pages one by one, each in front. On each
//! page the same script times every frame: idle, then the page scrolling itself,
//! then the browser's own smooth scroll. It reports to the fixture server, so no
//! browser is driven over DevTools or WebDriver while it measures. Runs take
//! turns between browsers. With `--blank-tiles`, each page is then fast
//! scrolled over DevTools and Chromium's trace counts the frames that showed
//! blank tiles. See docs/performance.md, Scrolling smoothness.

mod checker;
mod frames;
mod run;
mod summary;
mod tiles;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, bail};
use clap::Parser;
use serde::Serialize;
use tandem_memstat::browser::{Browser, Show};
use tandem_memstat::fixtures;
use tandem_memstat::host::{self, Machine};
use tracing_subscriber::EnvFilter;

use crate::run::RunResult;
use crate::summary::RunScore;

/// The repo root, for the default output path.
const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// Compare how smoothly browsers scroll the same pages.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// A browser to run: tandem, chrome, brave, edge, vivaldi, chromium, firefox,
    /// zen, or a path to an .app, such as another tandem build. Repeat for each.
    #[arg(long = "browser", value_name = "NAME", default_values_t = ["tandem".to_owned()])]
    browsers: Vec<String>,
    /// Runs of each browser.
    #[arg(long, default_value_t = 3)]
    runs: usize,
    /// Seconds each page is in front. The probe needs about 10.
    #[arg(long, default_value_t = 14)]
    dwell: u64,
    /// The display's refresh rate in Hz. Defaults to the fastest rate any
    /// browser drew at.
    #[arg(long)]
    display_hz: Option<f64>,
    /// Bring each browser in front and focus it. Takes the screen, so only the
    /// human passes it.
    #[arg(long)]
    front: bool,
    /// After each page's probe, fast scroll it over DevTools and count the
    /// frames that showed blank tiles, from Chromium's trace. Chromium browsers
    /// only. Each page stays in front longer to make room.
    #[arg(long)]
    blank_tiles: bool,
    /// The pages file, with `{port}` for the fixture server.
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/bench/fixtures/scroll.txt"))]
    pages: PathBuf,
    /// The tandem bundle.
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/bundle/tandem-shell.app"))]
    tandem_app: PathBuf,
    /// Where to write the results. Defaults to `target/scrollbench/<time>.json`.
    #[arg(long)]
    out: Option<PathBuf>,
}

/// Everything a benchmark run wrote, for comparing later.
#[derive(Debug, Serialize)]
struct Output<'a> {
    started: u64,
    machine: Machine,
    low_power: bool,
    display_hz: Option<f64>,
    front: bool,
    pages: &'a [String],
    scores: &'a [RunScore],
    runs: &'a [RunResult],
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_writer(std::io::stderr)
        .init();
    let args = Args::parse();
    let started = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let browsers = args
        .browsers
        .iter()
        .map(|b| Browser::resolve(b, &args.tandem_app))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let low_power = low_power();
    if low_power {
        tracing::warn!("Low Power Mode caps the display at 60 Hz. Turn it off for a 120 Hz run");
    }
    let pages = tandem_memstat::pages::read_pages(&args.pages)?;
    let port = fixtures::serve(fixtures::dir())?;
    let urls = fixtures::with_port(&pages, port);
    let show = if args.front {
        Show::Front
    } else {
        Show::Background
    };
    let _awake = host::keep_awake();
    let dwell = Duration::from_secs(args.dwell)
        + if args.blank_tiles {
            checker::BUDGET
        } else {
            Duration::ZERO
        };
    let mut runs = Vec::new();
    for run in 1..=args.runs {
        for browser in host::rotated(&browsers, run - 1) {
            tracing::info!(browser = %browser.name, run, "run starting");
            match run::run_once(browser, &urls, run, dwell, show, args.blank_tiles) {
                Ok(result) => {
                    if !result.missing.is_empty() {
                        tracing::warn!(browser = %browser.name, run, missing = ?result.missing, "pages did not finish");
                    }
                    runs.push(result);
                }
                Err(error) => {
                    tracing::error!(browser = %browser.name, run, error = format!("{error:#}"), "run failed");
                }
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    }
    if runs.is_empty() {
        bail!("no run finished");
    }
    // A pages file of live pages alone has no probe, so only blank tiles.
    let display_ms = summary::display_ms(&runs, args.display_hz);
    if display_ms.is_none() && runs.iter().all(|r| r.tiles.is_empty()) {
        bail!("no page reported its idle frames, so the display rate is unknown");
    }
    let scores: Vec<RunScore> = display_ms
        .map(|ms| runs.iter().map(|r| summary::score(r, ms)).collect())
        .unwrap_or_default();
    let out = args
        .out
        .clone()
        .unwrap_or_else(|| Path::new(REPO).join(format!("target/scrollbench/{started}.json")));
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let output = Output {
        started,
        machine: host::machine(),
        low_power,
        display_hz: display_ms.map(frames::hz),
        front: args.front,
        pages: &pages,
        scores: &scores,
        runs: &runs,
    };
    std::fs::write(&out, serde_json::to_string_pretty(&output)?)
        .with_context(|| format!("writing {}", out.display()))?;
    let names: Vec<String> = browsers.iter().map(|b| b.name.clone()).collect();
    let mut stdout = std::io::stdout();
    if let Some(ms) = display_ms {
        stdout.write_all(summary::render(&scores, &names, ms).as_bytes())?;
    }
    stdout.write_all(summary::render_tiles(&runs, &names).as_bytes())?;
    writeln!(stdout, "\nresults: {}", out.display())?;
    Ok(())
}

/// Whether Low Power Mode is on, which holds a ProMotion display at 60 Hz.
fn low_power() -> bool {
    std::process::Command::new("pmset")
        .arg("-g")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .is_some_and(|text| {
            text.lines().any(|l| {
                let mut words = l.split_whitespace();
                words.next() == Some("lowpowermode") && words.next() == Some("1")
            })
        })
}
