//! One run: start a browser on a fresh profile, sample its memory while the pages
//! settle, then quit it and wait until every process it started is gone.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use serde::Serialize;
use tandem_memory::{MemoryReport, Role, format};

use crate::browser::{Browser, Kind};

/// How long a browser gets to quit before it is killed.
const QUIT_WAIT: Duration = Duration::from_secs(15);

/// One sample of a run.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Sample {
    /// Seconds since the browser started.
    pub(crate) secs: u64,
    /// Total footprint, in bytes.
    pub(crate) total: u64,
    /// Renderer processes.
    pub(crate) renderers: usize,
}

/// What one run measured.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct RunResult {
    /// The browser's name.
    pub(crate) browser: String,
    /// Which run this was, from 1.
    pub(crate) run: usize,
    /// Every sample, in order.
    pub(crate) samples: Vec<Sample>,
    /// The tree at the last sample.
    pub(crate) last: MemoryReport,
}

impl RunResult {
    /// The settled total: the median of the last three samples, in bytes.
    pub(crate) fn settled(&self) -> u64 {
        let tail: Vec<u64> = self.samples.iter().rev().take(3).map(|s| s.total).collect();
        crate::summary::median(&tail)
    }

    /// The highest total over the run, in bytes.
    pub(crate) fn peak(&self) -> u64 {
        self.samples.iter().map(|s| s.total).max().unwrap_or(0)
    }
}

/// Settings shared by every run.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Timing {
    /// How long the pages get to load and settle.
    pub(crate) settle: Duration,
    /// Time between samples.
    pub(crate) interval: Duration,
    /// How long each tab is on screen before the next.
    pub(crate) dwell: Duration,
}

/// Starts `browser` with `urls`, samples it for `timing.settle`, then quits it.
pub(crate) fn run_once(
    browser: &Browser,
    run: usize,
    urls: &[String],
    timing: Timing,
    out: &mut impl std::io::Write,
) -> anyhow::Result<RunResult> {
    let dir = tempfile::Builder::new()
        .prefix("tandem-membench-")
        .tempdir()
        .context("making a profile dir")?;
    let devtools = match browser.kind {
        Kind::Chromium => Some(crate::visit::free_port()?),
        Kind::Tandem | Kind::Gecko => None,
    };
    let name = browser.process_name()?;
    let launch = browser.launch(dir.path(), urls, timing.dwell, devtools)?;
    let log = dir.path().join("browser.log");
    let pid = crate::launch::start(browser, &launch, &log)
        .with_context(|| format!("starting {}", browser.name))?;
    tracing::info!(browser = %browser.name, run, pid, "started");

    // Visits run beside the sampling, so their peak is measured too.
    let (pages, dwell) = (urls.len(), timing.dwell);
    let visits =
        devtools.map(|port| std::thread::spawn(move || crate::visit::chromium(port, pages, dwell)));
    let mut result = sample(browser, run, (pid, &name), &log, timing, out);
    if let Some(visits) = visits {
        let visited = visits
            .join()
            .map_err(|_| anyhow::anyhow!("the visit thread panicked"))
            .and_then(|r| r);
        if let Err(error) = visited {
            result = result.and(Err(error.context("visiting tabs")));
        }
    }
    let tree: Vec<(i32, String)> = result
        .as_ref()
        .map(|r| {
            r.last
                .processes
                .iter()
                .map(|p| (p.pid, p.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    quit(pid, &name, &tree);
    // The profile dir goes once the browser is gone.
    drop(dir);
    result
}

fn sample(
    browser: &Browser,
    run: usize,
    (pid, name): (i32, &str),
    log: &Path,
    timing: Timing,
    out: &mut impl std::io::Write,
) -> anyhow::Result<RunResult> {
    let start = Instant::now();
    let mut samples = Vec::new();
    let last = loop {
        std::thread::sleep(timing.interval);
        if !crate::launch::alive(pid, name) {
            bail!(
                "{} exited early{}",
                browser.name,
                crate::launch::log_tail(log)
            );
        }
        let report = tandem_memory::measure(pid).context("measuring")?;
        let secs = start.elapsed().as_secs();
        let renderers = report.role(Role::Renderer).count;
        writeln!(
            out,
            "  {:<10} run {run}  +{secs:>4}s  {:>11}  {renderers} renderers",
            browser.name,
            format::megabytes(report.total()),
        )?;
        samples.push(Sample {
            secs,
            total: report.total(),
            renderers,
        });
        if start.elapsed() >= timing.settle {
            break report;
        }
    };
    Ok(RunResult {
        browser: browser.name.clone(),
        run,
        samples,
        last,
    })
}

/// Asks the browser to quit, kills it if it does not, then waits for its helpers.
/// `tree` holds each helper's pid and name, so a pid reused by another process
/// is never touched.
fn quit(pid: i32, name: &str, tree: &[(i32, String)]) {
    signal("-TERM", &[pid]);
    if !wait_gone(&[(pid, name.to_owned())]) {
        tracing::warn!(pid, "browser did not quit, killing it");
        signal("-KILL", &[pid]);
    }
    // Helpers exit soon after their browser. Kill any that linger, so they do not
    // count against the next run.
    if !wait_gone(tree) {
        let alive = lingering(tree);
        tracing::warn!(?alive, "helpers lingered, killing them");
        signal("-KILL", &alive);
    }
}

/// Waits up to [`QUIT_WAIT`] for every process in `tree` to exit. False if some
/// are still running.
fn wait_gone(tree: &[(i32, String)]) -> bool {
    let deadline = Instant::now() + QUIT_WAIT;
    loop {
        if lingering(tree).is_empty() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// The pids in `tree` still running under the same executable name.
fn lingering(tree: &[(i32, String)]) -> Vec<i32> {
    let Ok(all) = tandem_memory::processes() else {
        return Vec::new();
    };
    tree.iter()
        .filter(|(pid, name)| all.iter().any(|p| p.pid == *pid && p.name == *name))
        .map(|(pid, _)| *pid)
        .collect()
}

fn signal(sig: &str, pids: &[i32]) {
    let status = Command::new("kill")
        .arg(sig)
        .args(pids.iter().map(i32::to_string))
        .stderr(std::process::Stdio::null())
        .status();
    if let Err(error) = status {
        tracing::warn!(%error, sig, "could not signal");
    }
}
