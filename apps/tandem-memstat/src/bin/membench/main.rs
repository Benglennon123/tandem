//! `tandem-membench`: how much memory tandem uses next to other browsers, for the
//! same pages.
//!
//! Each run starts one browser on a fresh profile with one tab per page, samples
//! its process tree while the pages settle, then quits it. Runs alternate between
//! browsers, so a slow network or a busy Mac hits all of them alike. The summary
//! takes the median over runs. Results go to a JSON file with the machine and the
//! pages, so a later run can be compared with it.
//!
//! It opens visible browser windows, so the human runs it. See docs/performance.md.

mod browser;
mod run;
mod summary;
mod visit;

use std::io::{BufRead as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, bail};
use clap::Parser;
use serde::Serialize;
use tracing_subscriber::EnvFilter;

use crate::browser::Browser;
use crate::run::{RunResult, Timing};
use crate::summary::Summary;

/// The repo root, for the default bundle, pages and output paths.
const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// Compare the memory tandem and other browsers use for the same pages.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// A browser to run: tandem, chrome, brave, edge, vivaldi, chromium, firefox, zen,
    /// or a path to an .app. Repeat for each. The first is the baseline.
    #[arg(long = "browser", value_name = "NAME", default_values = ["tandem", "chrome"])]
    browsers: Vec<String>,
    /// The tandem bundle to run. Build it with `just bundle-shell --release`.
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/bundle/tandem-shell.app"))]
    tandem_app: PathBuf,
    /// The pages to open, one URL per line.
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/bench/pages.txt"))]
    pages: PathBuf,
    /// Runs per browser.
    #[arg(long, default_value_t = 3)]
    runs: usize,
    /// Seconds the pages get to load and settle before the last sample.
    #[arg(long, default_value_t = 90)]
    settle: u64,
    /// Seconds between samples.
    #[arg(long, default_value_t = 5)]
    interval: u64,
    /// Milliseconds each tab is on screen before the next, in every browser.
    #[arg(long, default_value_t = 2000)]
    dwell: u64,
    /// Seconds to rest between runs, so the Mac calms down.
    #[arg(long, default_value_t = 10)]
    rest: u64,
    /// Where to write the JSON results. Defaults to target/membench/<time>.json.
    #[arg(long)]
    out: Option<PathBuf>,
    /// Start without asking first.
    #[arg(long, short)]
    yes: bool,
}

/// Everything a run of the benchmark wrote, for comparing later.
#[derive(Debug, Serialize)]
struct Results<'a> {
    started: u64,
    machine: Machine,
    pages: &'a [String],
    settle_secs: u64,
    dwell_ms: u64,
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
    let browsers = args
        .browsers
        .iter()
        .map(|b| Browser::resolve(b, &args.tandem_app))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let pages = read_pages(&args.pages)?;
    let timing = Timing {
        settle: Duration::from_secs(args.settle.max(args.interval)),
        interval: Duration::from_secs(args.interval.max(1)),
        dwell: Duration::from_millis(args.dwell),
    };

    let mut out = std::io::stdout().lock();
    let minutes = (browsers.len() * args.runs) as u64 * (args.settle + args.rest + 15) / 60 + 1;
    writeln!(
        out,
        "Opens {} pages in {} on fresh profiles, {} runs each, about {minutes} min.",
        pages.len(),
        browsers
            .iter()
            .map(|b| format!("{} {}", b.name, b.version))
            .collect::<Vec<_>>()
            .join(", "),
        args.runs
    )?;
    writeln!(
        out,
        "Windows will open and close. Leave the Mac awake and lightly used."
    )?;
    if !args.yes {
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
    for run in 1..=args.runs {
        for browser in &browsers {
            match run::run_once(browser, run, &pages, timing, &mut out) {
                Ok(result) => results.push(result),
                Err(error) => {
                    let failure = format!("{} run {run}: {error:#}", browser.name);
                    writeln!(out, "  failed: {failure}")?;
                    failures.push(failure);
                }
            }
            std::thread::sleep(Duration::from_secs(args.rest));
        }
    }

    let summaries = summary::summarize(&browsers, &results);
    writeln!(out, "\n{}", summary::table(&summaries))?;
    let path = args
        .out
        .unwrap_or_else(|| Path::new(REPO).join(format!("target/membench/{started}.json")));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).context("making the output dir")?;
    }
    let file =
        std::fs::File::create(&path).with_context(|| format!("writing {}", path.display()))?;
    let results = Results {
        started,
        machine: machine(),
        pages: &pages,
        settle_secs: args.settle,
        dwell_ms: args.dwell,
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

/// The URLs in a pages file, skipping blank lines and `#` comments.
fn read_pages(path: &Path) -> anyhow::Result<Vec<String>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let pages = parse_pages(&text);
    if let Some(bad) = pages.iter().find(|p| !p.starts_with("http")) {
        bail!("{}: not a URL: {bad}", path.display());
    }
    if pages.is_empty() {
        bail!("{}: no pages", path.display());
    }
    Ok(pages)
}

fn parse_pages(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect()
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
    fn pages_skip_comments_and_blanks() {
        let text = "# list\n\nhttps://a.example/\n  https://b.example/x  \n#https://c.example/\n";
        assert_eq!(
            parse_pages(text),
            ["https://a.example/", "https://b.example/x"]
        );
    }
}
