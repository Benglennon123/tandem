//! `tandem-respbench`: how responsive tandem is, measured the same way every time.
//!
//! Each run launches a browser in the background on a fresh profile, opens the
//! fixture pages and the live pages one by one, each in front, and on each page
//! scrolls with the wheel and presses scrolling keys over DevTools. tandem's page
//! timing script measures every page in every browser alike. In tandem a scripted
//! session of tab switches, the command bar, new and closed tabs, the sidebar and
//! split view follows, run inside the app through the same timed path as the
//! human's shortcuts. Then the browser quits with SIGTERM.
//!
//! Results go to a JSON file with every run, and the summary prints the median and
//! range over runs. tandem's windows show while it runs but never take focus, so
//! agents may run it. Chrome's runs are for the human. See docs/performance.md,
//! Responsiveness.

mod launch;
mod pages;
mod results;

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, bail};
use clap::Parser;
use serde::Serialize;
use tandem_memstat::fixtures;
use tandem_memstat::pages::read_pages;
use tandem_responsiveness::{daily, report};
use tracing_subscriber::EnvFilter;

use crate::pages::PageResult;
use crate::results::RunResult;

/// The repo root.
const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// Every browser's window, in points, as the memory benchmark uses.
const WINDOW: (u32, u32) = (1280, 820);

/// How long a page gets to appear after it should have opened.
const APPEAR_SLACK: Duration = Duration::from_secs(20);

#[derive(Debug, Parser)]
#[command(about = "Measure how responsive tandem is, the same way every run")]
struct Args {
    /// The tandem bundle.
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/bundle/tandem-shell.app"))]
    app: PathBuf,
    /// Browsers to run, in turn: `tandem`, `chrome`, or a path to a Chromium app.
    #[arg(long = "browser", default_value = "tandem")]
    browsers: Vec<String>,
    /// Runs of each browser.
    #[arg(long, default_value_t = 3)]
    runs: usize,
    /// Rounds of the scripted chrome session in tandem.
    #[arg(long, default_value_t = 3)]
    rounds: usize,
    /// Milliseconds between pages opening.
    #[arg(long, default_value_t = 7000)]
    gap_ms: u64,
    /// Skip the live pages and use the local fixtures only.
    #[arg(long)]
    no_live: bool,
    /// Where to write the results. Defaults to `target/respbench/<time>.json`.
    #[arg(long)]
    out: Option<PathBuf>,
}

/// Everything a benchmark run wrote, for comparing later.
#[derive(Debug, Serialize)]
struct Output<'a> {
    started: u64,
    machine: Machine,
    pages: &'a [String],
    gap_ms: u64,
    rounds: usize,
    ranges: Vec<results::BrowserRanges>,
    runs: &'a [RunResult],
}

#[derive(Debug, Serialize)]
struct Machine {
    model: String,
    chip: String,
    macos: String,
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_writer(std::io::stderr)
        .init();
    let args = Args::parse();
    let started = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let port = fixtures::serve(fixtures::dir())?;
    let mut urls = read_pages(&fixtures::dir().join("pages.txt"))?
        .into_iter()
        .map(|u| u.replace(fixtures::PORT, &port.to_string()))
        .collect::<Vec<_>>();
    if !args.no_live {
        let live = Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/pages.txt");
        urls.extend(read_pages(&live)?);
    }
    let mut runs = Vec::new();
    // Browsers take turns, so a busy Mac weighs on each alike.
    for run in 1..=args.runs {
        for browser in &args.browsers {
            tracing::info!(browser, run, "run starting");
            let result = match browser.as_str() {
                "tandem" => run_tandem(&args, &urls, run),
                other => run_chromium(&args, &chromium_app(other)?, other, &urls, run),
            };
            match result {
                Ok(result) => {
                    for failure in &result.failures {
                        tracing::warn!(browser, run, failure, "page not measured");
                    }
                    runs.push(result);
                }
                Err(error) => {
                    tracing::error!(browser, run, error = %format!("{error:#}"), "run failed")
                }
            }
        }
    }
    if runs.is_empty() {
        bail!("no run finished");
    }
    let ranges = results::ranges(&runs);
    let out = args
        .out
        .clone()
        .unwrap_or_else(|| Path::new(REPO).join(format!("target/respbench/{started}.json")));
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let output = Output {
        started,
        machine: machine(),
        pages: &urls,
        gap_ms: args.gap_ms,
        rounds: args.rounds,
        ranges,
        runs: &runs,
    };
    std::fs::write(&out, serde_json::to_string_pretty(&output)?)
        .with_context(|| format!("writing {}", out.display()))?;
    let text = results::render(&output.ranges);
    std::io::Write::write_all(&mut std::io::stdout(), text.as_bytes())?;
    std::io::Write::write_all(
        &mut std::io::stdout(),
        format!("results: {}\n", out.display()).as_bytes(),
    )?;
    Ok(())
}

/// One tandem run: pages first, then the scripted chrome session.
fn run_tandem(args: &Args, urls: &[String], run: usize) -> anyhow::Result<RunResult> {
    let dir = tempfile::Builder::new()
        .prefix("tandem-respbench")
        .tempdir()?;
    let profile = dir.path().join("profile");
    std::fs::create_dir_all(&profile)?;
    // Skip the first-run welcome, which would cover the window.
    std::fs::write(
        profile.join("settings.json"),
        r#"{"version":1,"welcome":{"shown":true}}"#,
    )?;
    let devtools = free_port()?;
    let start_file = dir.path().join("start");
    let log = dir.path().join("tandem.log");
    let env = vec![
        format!("TANDEM_PROFILE={}", profile.display()),
        format!("TANDEM_CEF_CACHE={}", dir.path().join("cef").display()),
        format!("TANDEM_SOCKET={}", dir.path().join("t.sock").display()),
        format!("TANDEM_LAUNCH_TAB_GAP_MS={}", args.gap_ms),
        // Launched in the background, tandem would act as if the person had left.
        "TANDEM_BENCH_FRONT_SECS=3600".into(),
        format!("TANDEM_BENCH_WINDOW={}x{}", WINDOW.0, WINDOW.1),
        "TANDEM_LAUNCH_BACKGROUND=1".into(),
        "TANDEM_TELEMETRY=off".into(),
        format!(
            "TANDEM_CHROMIUM_SWITCHES=--remote-debugging-port={devtools} --remote-allow-origins=*"
        ),
        format!("TANDEM_RESPONSIVENESS_SESSION={}", args.rounds),
        format!("TANDEM_RESPONSIVENESS_START={}", start_file.display()),
        format!(
            "TANDEM_RESPONSIVENESS_URL={}",
            urls.first().cloned().unwrap_or_default()
        ),
        "RUST_LOG=info,tandem::perf=debug".into(),
    ];
    let pid = launch::start(&args.app, &env, urls, &log)?;
    let measured = measure_pages(devtools, urls, args.gap_ms, None);
    let mut failures = measured.1;
    std::fs::write(&start_file, b"")?;
    let session = Duration::from_millis(600) * u32::try_from(args.rounds * 12).unwrap_or(u32::MAX);
    if !wait_for_log(
        &log,
        "responsiveness session done",
        session + Duration::from_secs(30),
    ) {
        failures.push("the scripted session did not finish".into());
    }
    // Keep the log before a failed quit returns, since a crash is when it is needed.
    let quit = launch::quit(pid);
    keep_log(&log, run);
    quit?;
    let app = daily::read(&daily::dir_in(&profile), 0)?;
    if app.is_empty() {
        failures.push("tandem kept no responsiveness file".into());
    }
    Ok(RunResult {
        browser: "tandem".into(),
        run,
        summary: report::summarize(&[results::run_tally(&app, &measured.0)]),
        pages: measured.0,
        failures,
    })
}

/// One run of a Chromium browser: the same pages, opened over DevTools at the same
/// pace, with the same input.
fn run_chromium(
    args: &Args,
    app: &Path,
    name: &str,
    urls: &[String],
    run: usize,
) -> anyhow::Result<RunResult> {
    let dir = tempfile::Builder::new()
        .prefix("respbench-chromium")
        .tempdir()?;
    let devtools = free_port()?;
    let mut launch_args = vec![
        format!("--user-data-dir={}", dir.path().display()),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        // tandem sets this too, so neither asks for the keychain.
        "--use-mock-keychain".into(),
        format!("--window-size={},{}", WINDOW.0, WINDOW.1),
        // Opened in the background, Chromium would count the window as covered and
        // slow its pages. tandem's window is in front, so this makes them alike.
        "--disable-backgrounding-occluded-windows".into(),
        format!("--remote-debugging-port={devtools}"),
    ];
    launch_args.extend(urls.first().cloned());
    let log = dir.path().join("browser.log");
    let pid = launch::start(app, &[], &launch_args, &log)?;
    let measured = measure_pages(devtools, urls, args.gap_ms, Some(Instant::now()));
    launch::quit(pid)?;
    Ok(RunResult {
        browser: name.to_owned(),
        run,
        summary: report::summarize(&[results::run_tally(&[], &measured.0)]),
        pages: measured.0,
        failures: measured.1,
    })
}

/// Measures each page as it opens. `opener` is when the browser started, for a
/// browser the benchmark opens tabs in itself, paced as tandem paces its own.
fn measure_pages(
    port: u16,
    urls: &[String],
    gap_ms: u64,
    opener: Option<Instant>,
) -> (Vec<PageResult>, Vec<String>) {
    let mut seen = Vec::new();
    let mut done = Vec::new();
    let mut failures = Vec::new();
    let gap = Duration::from_millis(gap_ms);
    for (i, url) in urls.iter().enumerate() {
        if let (Some(started), true) = (opener, i > 0) {
            let at = started + gap * u32::try_from(i).unwrap_or(u32::MAX);
            std::thread::sleep(at.saturating_duration_since(Instant::now()));
            if let Err(error) = tandem_memstat::cdp::open(port, url) {
                failures.push(format!("{url}: {error:#}"));
                continue;
            }
        }
        match pages::measure_next(port, &mut seen, gap + APPEAR_SLACK) {
            Ok(page) => done.push(page),
            Err(error) => failures.push(format!("{url}: {error:#}")),
        }
    }
    (done, failures)
}

fn chromium_app(name: &str) -> anyhow::Result<PathBuf> {
    let app = match name {
        "chrome" => PathBuf::from("/Applications/Google Chrome.app"),
        path => PathBuf::from(path),
    };
    if !app.exists() {
        bail!("{} is not installed", app.display());
    }
    Ok(app)
}

/// Whether `needle` shows in `log` within `wait`.
fn wait_for_log(log: &Path, needle: &str, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    while Instant::now() < deadline {
        if std::fs::read_to_string(log).is_ok_and(|text| text.contains(needle)) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    false
}

/// Copies a run's log next to the results, for reading later.
fn keep_log(log: &Path, run: usize) {
    let dir = Path::new(REPO).join("target/respbench/logs");
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::copy(log, dir.join(format!("tandem-run{run}.log")));
    }
}

fn free_port() -> anyhow::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").context("finding a free port")?;
    Ok(listener.local_addr()?.port())
}

fn machine() -> Machine {
    let run = |cmd: &str, args: &[&str]| {
        std::process::Command::new(cmd)
            .args(args)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default()
    };
    Machine {
        model: run("sysctl", &["-n", "hw.model"]),
        chip: run("sysctl", &["-n", "machdep.cpu.brand_string"]),
        macos: run("sw_vers", &["-productVersion"]),
    }
}
