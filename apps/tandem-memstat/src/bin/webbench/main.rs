//! `tandem-webbench`: the standard browser speed benchmarks from browserbench.org,
//! Speedometer 3.1, JetStream 2.2 and MotionMark 1.3, in tandem and in Chrome of the
//! same Chromium major.
//!
//! tandem and Chrome share an engine, so their scores should match. A gap points at
//! something tandem adds: CEF, the ad blocker, its Chromium switches or its CEF
//! build. tandem runs twice, with blocking on as it ships and off.
//!
//! Each run launches one browser on a fresh profile with the same window size, opens
//! one benchmark as its first tab, starts it and reads its score over DevTools, then
//! quits. Browsers take turns. A real run brings each window in front, since a
//! hidden or unfocused page is throttled, so only the human runs it. `--check` runs
//! hidden and shortened, to check the automation, and its numbers are not valid.
//! See docs/performance.md, Web benchmarks.

mod report;
mod run;
mod suite;

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, bail};
use clap::Parser;
use serde::Serialize;
use tandem_memstat::browser::{Browser, Kind, Show};
use tandem_memstat::host::{self, Machine};
use tracing_subscriber::EnvFilter;

use crate::run::{Contender, Mode, RunResult};
use crate::suite::Bench;

/// The repo root.
const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// The browser the others are compared with.
const BASELINE: &str = "chrome";

#[derive(Debug, Parser)]
#[command(about = "Run Speedometer, JetStream and MotionMark in tandem and Chrome")]
struct Args {
    /// The tandem bundle. Build it with `just bundle-shell --release`.
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/bundle/tandem-shell.app"))]
    app: PathBuf,
    /// The Chrome to compare with: `chrome`, or a path to a Chromium app.
    #[arg(long, default_value = "chrome")]
    chrome: String,
    /// Benchmarks to run. All three when not given.
    #[arg(long = "bench", value_enum)]
    benches: Vec<Bench>,
    /// Runs of each benchmark in each browser.
    #[arg(long)]
    runs: Option<usize>,
    /// Skip tandem with blocking off.
    #[arg(long)]
    no_unblocked: bool,
    /// Check the automation: hidden launches, shortened benchmarks, one run.
    /// Never takes focus, so agents may run it. The numbers are not valid.
    #[arg(long)]
    check: bool,
    /// Run even if tandem's Chromium major differs from Chrome's.
    #[arg(long)]
    any_version: bool,
    /// Where results go. Defaults to `bench/baselines/web`, or `target/webbench`
    /// for a check.
    #[arg(long)]
    out: Option<PathBuf>,
}

/// Everything a benchmark wrote, for comparing later.
#[derive(Debug, Serialize)]
struct Output<'a> {
    date: String,
    check: bool,
    machine: &'a Machine,
    load_before: String,
    warnings: &'a [String],
    versions: &'a [(String, String)],
    summary: &'a [report::Line],
    runs: &'a [RunResult],
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_writer(std::io::stderr)
        .init();
    let args = Args::parse();
    if building_chromium() {
        bail!(
            "a Chromium build is running (autoninja). Its load makes the numbers worthless, so wait for it to finish"
        );
    }
    let contenders = contenders(&args)?;
    let benches = if args.benches.is_empty() {
        Bench::ALL.to_vec()
    } else {
        args.benches.clone()
    };
    let runs = args.runs.unwrap_or(if args.check { 1 } else { 3 });
    let mode = Mode {
        show: if args.check {
            Show::Hidden
        } else {
            Show::Front
        },
        quick: args.check,
    };
    let machine = host::machine();
    let load_before = load_average();
    let mut warnings = conditions(&machine, &load_before);
    for warning in &warnings {
        tracing::warn!(warning, "conditions");
    }
    let _awake = host::keep_awake();
    let mut results: Vec<RunResult> = Vec::new();
    let mut stopped = None;
    // Browsers take turns, and each benchmark of each run starts with the next one,
    // so none always runs first or on a Mac warm from the others.
    'runs: for run in 1..=runs {
        for (b, bench) in benches.iter().enumerate() {
            for who in host::rotated(&contenders, run - 1 + b) {
                if building_chromium() {
                    stopped = Some("a Chromium build started, so the run stopped".to_owned());
                    break 'runs;
                }
                let result = run::run(who, *bench, run, mode);
                match (&result.score, &result.error) {
                    (Some(score), None) => {
                        tracing::info!(browser = %who.name, bench = bench.title(), run, score, seconds = result.seconds, visible = result.visible_throughout, "scored")
                    }
                    (_, error) => {
                        tracing::error!(browser = %who.name, bench = bench.title(), run, error = error.as_deref().unwrap_or("no score"), "run failed")
                    }
                }
                results.push(result);
                if !args.any_version
                    && let Some(mismatch) = version_mismatch(&results)
                {
                    bail!("{mismatch}. Compare the same Chromium major, or pass --any-version");
                }
            }
        }
    }
    warnings.extend(stopped);
    if results
        .iter()
        .any(|r| r.score.is_some() && !r.visible_throughout)
    {
        warnings.push("some runs saw the page hidden or unfocused and are left out".into());
    }
    let names: Vec<String> = contenders.iter().map(|c| c.name.clone()).collect();
    let summary = report::summarize(&results, &names, BASELINE);
    let versions = versions(&contenders, &results);
    let date = today();
    let out_dir = args.out.clone().unwrap_or_else(|| {
        Path::new(REPO).join(if args.check {
            "target/webbench"
        } else {
            "bench/baselines/web"
        })
    });
    std::fs::create_dir_all(&out_dir).with_context(|| format!("creating {}", out_dir.display()))?;
    let json = free_name(&out_dir, &date);
    let output = Output {
        date: date.clone(),
        check: args.check,
        machine: &machine,
        load_before,
        warnings: &warnings,
        versions: &versions,
        summary: &summary,
        runs: &results,
    };
    std::fs::write(&json, serde_json::to_string_pretty(&output)?)
        .with_context(|| format!("writing {}", json.display()))?;
    let header = report::Header {
        date: &date,
        machine: &format!(
            "{} ({}), macOS {}",
            machine.chip, machine.model, machine.macos
        ),
        versions: &versions,
        runs,
        check: args.check,
        warnings: &warnings,
    };
    let text = report::markdown(&header, &summary, BASELINE);
    let md = json.with_extension("md");
    std::fs::write(&md, &text).with_context(|| format!("writing {}", md.display()))?;
    let mut stdout = std::io::stdout();
    std::io::Write::write_all(&mut stdout, text.as_bytes())?;
    std::io::Write::write_all(
        &mut stdout,
        format!("\nresults: {}\n", json.display()).as_bytes(),
    )?;
    Ok(())
}

/// tandem with blocking on, as it ships, tandem with it off unless skipped, and
/// Chrome. A check skips tandem with blocking off: it runs the same automation, and
/// unit tests cover the setting.
fn contenders(args: &Args) -> anyhow::Result<Vec<Contender>> {
    let tandem = Browser::resolve("tandem", &args.app)?;
    let chrome = Browser::resolve(&args.chrome, &args.app)?;
    if chrome.kind != Kind::Chromium {
        bail!("{} is not a Chromium browser", args.chrome);
    }
    let mut all = vec![Contender {
        name: "tandem".into(),
        browser: tandem.clone(),
        blocking: true,
    }];
    if !args.no_unblocked && !args.check {
        all.push(Contender {
            name: "tandem-unblocked".into(),
            browser: tandem,
            blocking: false,
        });
    }
    all.push(Contender {
        name: BASELINE.into(),
        browser: chrome,
        blocking: false,
    });
    Ok(all)
}

/// Whether a Chromium build is running on this Mac.
fn building_chromium() -> bool {
    Command::new("pgrep")
        .args(["-f", "autoninja"])
        .output()
        .is_ok_and(|o| !o.stdout.is_empty())
}

/// The load average, as `sysctl` gives it.
fn load_average() -> String {
    Command::new("sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// Warnings about the Mac before the run.
fn conditions(machine: &Machine, load: &str) -> Vec<String> {
    let mut warnings = Vec::new();
    if machine.on_battery {
        warnings.push("on battery, which can lower clocks".into());
    }
    let one_minute = load
        .trim_matches(|c| c == '{' || c == '}' || c == ' ')
        .split_whitespace()
        .next()
        .and_then(|n| n.parse::<f64>().ok());
    if let Some(load) = one_minute.filter(|l| *l > 3.0) {
        warnings.push(format!("the Mac was busy before the run, load {load:.1}"));
    }
    warnings
}

/// A message when the browsers' Chromium majors differ.
fn version_mismatch(results: &[RunResult]) -> Option<String> {
    let mut seen: Vec<(&str, &str)> = Vec::new();
    for r in results {
        if let Some(major) = major(&r.version)
            && !seen.iter().any(|(b, _)| *b == r.browser)
        {
            seen.push((&r.browser, major));
        }
    }
    let (first, major) = *seen.first()?;
    let (other, theirs) = seen.iter().find(|(_, m)| *m != major)?;
    Some(format!(
        "{first} runs Chromium {major} and {other} runs {theirs}"
    ))
}

/// The major version in a DevTools product string, such as `158` in
/// `Chrome/158.0.8127.108`.
fn major(version: &str) -> Option<&str> {
    let (_, number) = version.split_once('/')?;
    number.split('.').next().filter(|m| !m.is_empty())
}

/// Each contender with the version DevTools reported, or the bundle's.
fn versions(contenders: &[Contender], results: &[RunResult]) -> Vec<(String, String)> {
    contenders
        .iter()
        .map(|c| {
            let reported = results
                .iter()
                .find(|r| r.browser == c.name && !r.version.is_empty())
                .map(|r| r.version.clone());
            let version = match reported {
                Some(v) => format!("{v}, bundle {}", c.browser.version),
                None => format!("bundle {}", c.browser.version),
            };
            (c.name.clone(), version)
        })
        .collect()
}

fn today() -> String {
    Command::new("date")
        .arg("+%Y-%m-%d")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_else(|_| "undated".into())
}

/// `<dir>/<date>.json`, or `<date>-2.json` and on when that is taken.
fn free_name(dir: &Path, date: &str) -> PathBuf {
    let mut path = dir.join(format!("{date}.json"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{date}-{n}.json"));
        n += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn result(browser: &str, version: &str) -> RunResult {
        RunResult {
            browser: browser.into(),
            bench: Bench::Speedometer,
            run: 1,
            version: version.into(),
            score: None,
            page: Value::Null,
            window: Value::Null,
            visible_throughout: true,
            seconds: 0.0,
            error: None,
        }
    }

    #[test]
    fn the_major_comes_from_the_devtools_product() {
        assert_eq!(major("Chrome/158.0.8127.108"), Some("158"));
        assert_eq!(major("HeadlessChrome/131.0.1"), Some("131"));
        assert_eq!(major(""), None);
    }

    #[test]
    fn different_majors_stop_the_run() {
        let same = [
            result("tandem", "Chrome/158.0.1"),
            result("chrome", "Chrome/158.0.8127.108"),
        ];
        assert_eq!(version_mismatch(&same), None);
        let differ = [
            result("tandem", "Chrome/158.0.1"),
            result("chrome", "Chrome/159.0.1"),
        ];
        let message = version_mismatch(&differ).unwrap_or_default();
        assert!(
            message.contains("tandem runs Chromium 158 and chrome runs 159"),
            "{message}"
        );
        assert_eq!(version_mismatch(&[result("tandem", "")]), None);
    }

    #[test]
    fn a_busy_mac_or_battery_warns() {
        let mut machine = Machine {
            model: String::new(),
            chip: String::new(),
            memory_gb: 0,
            macos: String::new(),
            on_battery: false,
        };
        assert!(conditions(&machine, "{ 1.20 1.10 1.00 }").is_empty());
        let busy = conditions(&machine, "{ 7.50 6.00 5.00 }");
        assert_eq!(busy, ["the Mac was busy before the run, load 7.5"]);
        machine.on_battery = true;
        assert_eq!(conditions(&machine, "").len(), 1);
    }

    #[test]
    fn a_second_run_on_one_day_gets_its_own_file() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let first = free_name(dir.path(), "2026-12-05");
        assert!(first.ends_with("2026-12-05.json"));
        std::fs::write(&first, "{}")?;
        assert!(free_name(dir.path(), "2026-12-05").ends_with("2026-12-05-2.json"));
        Ok(())
    }
}
