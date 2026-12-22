//! `--everyday`: memory as tandem mostly runs for a person, with one page in front
//! and tandem left in the background.
//!
//! One tab walks through fixture sites first, so the browser process has grown.
//! Then a page like a pull request opens in a tab of its own, the walked tab closes,
//! and tandem counts as in the background until the last measurement, past two of its
//! cache reliefs. The report breaks each measurement down by role, next to the
//! medians of one person's memory history. See docs/performance.md.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, bail};
use serde::Serialize;
use tandem_memory::feel::Note;
use tandem_memory::format::whole_megabytes;

use crate::args::Args;
use crate::browser::Kind;
use crate::run::{MARK_SAMPLES, RunResult, Sample};
use crate::schedule::Schedule;
use crate::summary::median;

/// How long the walk stays on each page.
const DWELL: Duration = Duration::from_secs(10);
/// How long the last page is in front before tandem counts as in the background.
const SETTLE: Duration = Duration::from_secs(30);
/// Minutes in the background to measure at: after the first background relief, one
/// to two minutes in, and after the second, five minutes later.
const AWAY_MINUTES: [u64; 2] = [3, 8];

/// Each part of the tree the report shows.
const PARTS: [&str; 5] = ["total", "browser", "renderers", "gpu", "utility"];
/// The medians of those in one person's memory history, December 16 to 21 2026,
/// release 0.2.x, 8,406 samples, in megabytes.
const HISTORY_MB: [u64; 5] = [531, 168, 166, 103, 61];

/// The day script for `pages`, the first of which is already open, and how long it
/// takes until the last page is in front.
fn script(pages: &[String]) -> (String, Duration) {
    let mut out = String::new();
    let mut length = Duration::ZERO;
    let mut wait = |out: &mut String| {
        let _ = writeln!(out, "wait {}", DWELL.as_secs());
        length += DWELL;
    };
    wait(&mut out);
    if let Some((front, walk)) = pages.get(1..).and_then(<[String]>::split_last) {
        for page in walk {
            let _ = writeln!(out, "go {page}");
            wait(&mut out);
        }
        let _ = writeln!(out, "open {front}\nclose 1");
    }
    (out, length)
}

/// A sample's parts, in the order of [`PARTS`], in megabytes.
fn parts(sample: &Sample) -> [u64; 5] {
    [
        sample.total,
        sample.browser,
        sample.renderer,
        sample.gpu,
        sample.utility,
    ]
    .map(whole_megabytes)
}

/// Each part at `secs` in one run: the median of the last samples up to it.
fn at(samples: &[Sample], secs: u64) -> [u64; 5] {
    let upto = samples.partition_point(|s| s.secs <= secs);
    let tail: Vec<[u64; 5]> = samples[..upto]
        .iter()
        .rev()
        .take(MARK_SAMPLES)
        .map(parts)
        .collect();
    std::array::from_fn(|i| median(&tail.iter().map(|p| p[i]).collect::<Vec<_>>()))
}

/// One variant at one mark, over its runs. Sizes are in megabytes, in the order of
/// [`PARTS`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Row {
    browser: String,
    mark: String,
    runs: usize,
    median: [u64; 5],
    min: [u64; 5],
    max: [u64; 5],
}

/// A row for each mark of the runs of `browser`.
fn rows(browser: &str, runs: &[&RunResult]) -> Vec<Row> {
    let Some(first) = runs.first() else {
        return Vec::new();
    };
    first
        .marks
        .iter()
        .enumerate()
        .map(|(n, measured)| {
            let each: Vec<[u64; 5]> = runs
                .iter()
                .map(|r| at(&r.samples, measured.mark.secs))
                .collect();
            let over = |f: &dyn Fn(&[u64]) -> u64| -> [u64; 5] {
                std::array::from_fn(|i| f(&each.iter().map(|p| p[i]).collect::<Vec<_>>()))
            };
            Row {
                browser: browser.to_owned(),
                mark: if n == 0 {
                    "in front".to_owned()
                } else {
                    measured.mark.label.replace("idle", "away")
                },
                runs: runs.len(),
                median: over(&median),
                min: over(&|v| v.iter().copied().min().unwrap_or(0)),
                max: over(&|v| v.iter().copied().max().unwrap_or(0)),
            }
        })
        .collect()
}

/// The table: each variant at each mark by role, then the last mark of the first
/// variant next to the history.
fn table(rows: &[Row]) -> String {
    let mut out = String::new();
    let _ = write!(out, "{:<12} {:<11} {:>4}", "", "MB", "runs");
    for part in PARTS {
        let _ = write!(out, " {part:>17}");
    }
    let _ = writeln!(out);
    for row in rows {
        let _ = write!(out, "{:<12} {:<11} {:>4}", row.browser, row.mark, row.runs);
        for i in 0..PARTS.len() {
            let range = format!("{} ({}-{})", row.median[i], row.min[i], row.max[i]);
            let _ = write!(out, " {range:>17}");
        }
        let _ = writeln!(out);
    }
    let base = rows.first().map(|r| r.browser.as_str());
    if let Some(last) = rows.iter().rfind(|r| Some(r.browser.as_str()) == base) {
        let _ = write!(out, "{:<12} {:<11} {:>4}", "history", "median", "");
        for mb in HISTORY_MB {
            let _ = write!(out, " {mb:>17}");
        }
        let _ = write!(out, "\n{:<12} {:<11} {:>4}", last.browser, "less that", "");
        for (mb, history) in last.median.iter().zip(HISTORY_MB) {
            let _ = write!(out, " {:>+17}", mb.cast_signed() - history.cast_signed());
        }
        let _ = writeln!(out);
    }
    out
}

/// One line on what each cache relief of a run gave back.
fn relief_line(reliefs: &[Note]) -> String {
    let each: Vec<String> = reliefs
        .iter()
        .filter_map(|note| match note {
            Note::Relief {
                relief,
                browser_before_mb,
                browser_after_mb,
                total_before_mb,
                total_after_mb,
                ..
            } => Some(format!(
                "{} browser {browser_before_mb} to {browser_after_mb}, total {total_before_mb} to {total_after_mb} MB",
                relief.label()
            )),
            _ => None,
        })
        .collect();
    if each.is_empty() {
        "no cache relief".to_owned()
    } else {
        format!("reliefs: {}", each.join("; "))
    }
}

/// What the benchmark wrote, for comparing later.
#[derive(Debug, Serialize)]
struct Results<'a> {
    started: u64,
    mode: &'static str,
    script: &'a str,
    parts: [&'static str; 5],
    history_mb: [u64; 5],
    rows: &'a [Row],
    runs: &'a [RunResult],
    failures: &'a [String],
}

/// Runs the everyday benchmark.
pub(crate) fn run(args: &Args) -> anyhow::Result<()> {
    let plan = args.plan()?;
    if plan.subjects.iter().any(|s| s.kind != Kind::Tandem) {
        bail!("--everyday runs tandem and its variants only, in the background");
    }
    let port = tandem_memstat::fixtures::serve(tandem_memstat::fixtures::dir())?;
    let pages = crate::fixtures::with_port(&tandem_memstat::pages::read_pages(&plan.pages)?, port);
    let (script, walk) = script(&pages);
    let folder = tempfile::Builder::new()
        .prefix("tandem-everyday-")
        .tempdir()
        .context("making the script dir")?;
    let path = folder.path().join("walk.txt");
    std::fs::write(&path, &script).context("writing the walk")?;
    let schedule = Schedule {
        dwell: Duration::ZERO,
        steps: vec![1],
        hold: walk + SETTLE,
        idle: if plan.schedule.idle.is_empty() {
            AWAY_MINUTES.map(|m| Duration::from_secs(m * 60)).to_vec()
        } else {
            plan.schedule.idle.clone()
        },
        interval: plan.schedule.interval,
    };
    schedule.check(1)?;

    let mut out = std::io::stdout().lock();
    let per_run = schedule.length() + plan.rest + Duration::from_secs(5);
    let minutes = (plan.subjects.len() * plan.runs) as u64 * per_run.as_secs() / 60 + 1;
    writeln!(
        out,
        "Walks through {} fixture pages, then leaves one in front and tandem in the background. {} runs each, about {minutes} min.",
        pages.len(),
        plan.runs,
    )?;
    let _awake = crate::host::keep_awake();
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut results: Vec<RunResult> = Vec::new();
    let mut failures = Vec::new();
    for run in 1..=plan.runs {
        for subject in crate::host::rotated(&plan.subjects, run - 1) {
            let mut browser = subject.clone();
            browser
                .env
                .push(format!("TANDEM_BENCH_DAY={}", path.display()));
            // A run lasts minutes, so its window stays behind the human's.
            browser.env.push("TANDEM_BENCH_BEHIND=1".to_owned());
            match crate::run::run_once(&browser, run, &pages[..1], (&schedule, false), &mut out) {
                Ok(result) => {
                    writeln!(out, "  {}", relief_line(&result.reliefs))?;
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

    let rows: Vec<Row> = plan
        .subjects
        .iter()
        .flat_map(|s| {
            let runs: Vec<&RunResult> = results.iter().filter(|r| r.browser == s.name).collect();
            rows(&s.name, &runs)
        })
        .collect();
    writeln!(out, "\n{}", table(&rows))?;
    let file = args.out.clone().unwrap_or_else(|| {
        Path::new(crate::REPO).join(format!("target/membench/everyday/{started}.json"))
    });
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).context("making the output dir")?;
    }
    let writer =
        std::fs::File::create(&file).with_context(|| format!("writing {}", file.display()))?;
    let results = Results {
        started,
        mode: "everyday",
        script: &script,
        parts: PARTS,
        history_mb: HISTORY_MB,
        rows: &rows,
        runs: &results,
        failures: &failures,
    };
    serde_json::to_writer_pretty(writer, &results).context("writing json")?;
    writeln!(out, "Saved {}", file.display())?;
    if rows.is_empty() {
        bail!("no run finished");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_walk_ends_with_one_tab_on_the_last_page() {
        let pages = ["http://a/", "http://b/", "http://c/"].map(str::to_owned);
        let (script, length) = script(&pages);
        assert_eq!(
            script,
            "wait 10\ngo http://b/\nwait 10\nopen http://c/\nclose 1\n"
        );
        assert_eq!(length, DWELL * 2);
    }

    #[test]
    fn a_mark_takes_the_median_of_each_part_before_it() {
        let sample = |secs, mb: u64| Sample {
            secs,
            total: mb << 20,
            renderers: 1,
            browser: (mb / 2) << 20,
            renderer: 0,
            gpu: 0,
            utility: 7 << 20,
            largest_renderer: 0,
        };
        let samples = [
            sample(3, 900),
            sample(6, 100),
            sample(9, 300),
            sample(12, 200),
            sample(15, 800),
        ];
        assert_eq!(at(&samples, 12), [200, 100, 0, 0, 7]);
    }

    #[test]
    fn the_table_sets_the_first_variant_next_to_the_history() {
        let row = |browser: &str, total| Row {
            browser: browser.to_owned(),
            mark: "away 8 min".to_owned(),
            runs: 1,
            median: [total, 100, 166, 103, 61],
            min: [total, 100, 166, 103, 61],
            max: [total, 100, 166, 103, 61],
        };
        let table = table(&[row("tandem", 500), row("b", 900)]);
        let last = table.lines().last().unwrap_or_default();
        let numbers: Vec<&str> = last.split_whitespace().skip(3).collect();
        assert_eq!(numbers, ["-31", "-68", "+0", "+0", "+0"]);
    }
}
