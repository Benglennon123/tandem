//! One run: start a browser on a fresh profile, open its tabs on the schedule,
//! sample its memory throughout, then quit it and wait until every process it
//! started is gone.

use std::path::Path;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use serde::Serialize;
use tandem_memory::feel::Note;
use tandem_memory::history::TopProcess;
use tandem_memory::{MemoryReport, Role, format};

use crate::browser::{Browser, Kind};
use crate::open::Driver;
use crate::schedule::{Mark, Schedule};

/// Samples averaged at each mark, the last ones before it.
pub(crate) const MARK_SAMPLES: usize = 3;
/// How often to print progress between marks.
const PROGRESS: Duration = Duration::from_secs(60);

/// One sample of a run.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Sample {
    /// Seconds since the browser started.
    pub(crate) secs: u64,
    /// Total footprint, in bytes.
    pub(crate) total: u64,
    /// Renderer processes.
    pub(crate) renderers: usize,
    /// The browser process, in bytes.
    pub(crate) browser: u64,
    /// Every renderer together, in bytes.
    pub(crate) renderer: u64,
    /// GPU processes, in bytes.
    pub(crate) gpu: u64,
    /// Utility processes, in bytes.
    pub(crate) utility: u64,
    /// The largest renderer, in bytes. With `browser` and `gpu`, it shows when an
    /// outlier grew, which the last sample alone cannot.
    pub(crate) largest_renderer: u64,
}

/// What a run measured at one mark.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Measured {
    /// Where in the schedule.
    #[serde(flatten)]
    pub(crate) mark: Mark,
    /// The median of the last samples up to the mark, in bytes.
    pub(crate) total: u64,
}

/// What one run measured.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct RunResult {
    /// The browser's name.
    pub(crate) browser: String,
    /// Which run this was, from 1.
    pub(crate) run: usize,
    /// The total at each mark of the schedule.
    pub(crate) marks: Vec<Measured>,
    /// Every sample, in order.
    pub(crate) samples: Vec<Sample>,
    /// The tree at the last sample.
    pub(crate) last: MemoryReport,
    /// The page viewport the fixture pages reported, in CSS pixels, if any did.
    pub(crate) viewport: Option<(u32, u32)>,
    /// With `--off-screen`, how many fixture pages last said they were visible.
    /// One, the front tab, is right. More means hidden tabs kept painting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) visible_pages: Option<usize>,
    /// tandem's largest renderers in the last sample it kept, with their sites.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) sites: Vec<TopProcess>,
    /// What tandem kept of its unloads, returns and back steps.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) day: Option<crate::day::DayFeel>,
    /// What tandem kept of its cache reliefs, in order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) reliefs: Vec<Note>,
}

impl RunResult {
    /// The highest total over the run, in bytes.
    pub(crate) fn peak(&self) -> u64 {
        self.samples.iter().map(|s| s.total).max().unwrap_or(0)
    }
}

/// The total at each mark: the median of the last samples at or before it.
pub(crate) fn measure(samples: &[Sample], marks: &[Mark]) -> Vec<Measured> {
    marks
        .iter()
        .map(|mark| {
            let upto = samples.partition_point(|s| s.secs <= mark.secs);
            let tail: Vec<u64> = samples[..upto]
                .iter()
                .rev()
                .take(MARK_SAMPLES)
                .map(|s| s.total)
                .collect();
            Measured {
                mark: mark.clone(),
                total: crate::summary::median(&tail),
            }
        })
        .collect()
}

/// Starts `browser` with the first of `urls`, opens the rest on `schedule`,
/// samples it until the schedule ends, then quits it.
pub(crate) fn run_once(
    browser: &Browser,
    run: usize,
    urls: &[String],
    (schedule, off_screen): (&Schedule, bool),
    out: &mut impl std::io::Write,
) -> anyhow::Result<RunResult> {
    let mut browser = browser.clone();
    if off_screen && browser.kind == Kind::Tandem {
        // Off screen, as Chrome's window, never in front of the human's.
        browser.env.push("TANDEM_BENCH_OFF_SCREEN=1".into());
    }
    let browser = &browser;
    let dir = tempfile::Builder::new()
        .prefix("tandem-membench-")
        .tempdir()
        .context("making a profile dir")?;
    let urls = &urls[..schedule.tabs().min(urls.len())];
    let driver = match browser.kind {
        Kind::Tandem => None,
        Kind::Chromium => Some(Driver::Devtools(crate::open::free_port()?)),
        Kind::Gecko => Some(Driver::Bidi(crate::open::free_port()?)),
        Kind::Ardia => Some(Driver::Ardia(dir.path().to_path_buf())),
    };
    let gaps = schedule.gaps();
    let name = browser.process_name()?;
    let mut launch = browser.launch(dir.path(), urls, schedule, driver.as_ref())?;
    if off_screen && browser.kind == Kind::Ardia {
        // Ardia keeps its window on a display, so off screen it runs hidden. Its
        // front tab stays visible and painting while hidden.
        launch.show = crate::browser::Show::Hidden;
    }
    // Only this run's pages report their viewport and visibility.
    tandem_memstat::fixtures::take_viewports();
    tandem_memstat::fixtures::take_reports();
    let log = dir.path().join("browser.log");
    let pid = crate::launch::start(browser, &launch, &log)
        .with_context(|| format!("starting {}", browser.name))?;
    tracing::info!(browser = %browser.name, run, pid, "started");

    // Tabs open beside the sampling, so their peak is measured too.
    let stop = Arc::new(AtomicBool::new(false));
    let opener = driver.map(|driver| {
        let stop = Arc::clone(&stop);
        let (rest, gaps) = if driver.opens_first_tab() {
            let first = std::iter::once(Duration::ZERO);
            (urls.to_vec(), first.chain(gaps.iter().copied()).collect())
        } else {
            (urls[1..].to_vec(), gaps.clone())
        };
        std::thread::spawn(move || {
            // Off screen, new tabs come to the front of the window without
            // activating it, so the browser never comes in front of the human's.
            let place = if off_screen {
                crate::open::Place::OffScreen
            } else {
                crate::open::Place::Front
            };
            let opened = crate::open::open_tabs(&driver, &rest, &gaps, &stop, place);
            // Say so now: the run itself only fails once its schedule ends.
            if let Err(error) = &opened {
                tracing::error!(error = format!("{error:#}"), "tabs stopped opening");
            }
            opened
        })
    });
    let mut result = sample(browser, run, (pid, &name), &log, schedule, out);
    stop.store(true, Ordering::Relaxed);
    if let Some(opener) = opener {
        let opened = opener
            .join()
            .map_err(|_| anyhow::anyhow!("the tab thread panicked"))
            .and_then(|r| r);
        if let Err(error) = opened {
            result = result.and(Err(error.context("opening tabs")));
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
    // Read before quitting: tandem hides its windows as it quits.
    let reports = tandem_memstat::fixtures::take_reports();
    crate::launch::quit(pid, &name, &tree);
    if let Ok(result) = &mut result {
        if off_screen {
            let visible = visible_pages(&reports);
            writeln!(out, "  pages visible at the end: {visible}")?;
            result.visible_pages = Some(visible);
        }
        result.viewport = typical(&tandem_memstat::fixtures::take_viewports());
        result.sites = renderer_sites(&dir.path().join("profile"));
        if browser.kind == Kind::Tandem {
            result.day = crate::day::read(&dir.path().join("profile"));
            result.reliefs = reliefs(&dir.path().join("profile"));
        }
        print_sites(out, &result.sites)?;
    }
    // The profile dir goes once the browser is gone.
    drop(dir);
    result
}

/// How many pages last said they were visible.
fn visible_pages(reports: &[tandem_memstat::fixtures::PageReport]) -> usize {
    let mut last = std::collections::BTreeMap::new();
    for report in reports {
        if let tandem_memstat::fixtures::PageReport::Visibility { host, state } = report {
            last.insert(host.as_str(), state.as_str());
        }
    }
    last.values().filter(|s| **s == "visible").count()
}

fn sample(
    browser: &Browser,
    run: usize,
    (pid, name): (i32, &str),
    log: &Path,
    schedule: &Schedule,
    out: &mut impl std::io::Write,
) -> anyhow::Result<RunResult> {
    let start = Instant::now();
    let marks = schedule.marks();
    let mut next_mark = marks.iter().peekable();
    let mut printed = Duration::ZERO;
    let mut samples = Vec::new();
    let last = loop {
        std::thread::sleep(schedule.interval);
        if !crate::launch::alive(pid, name) {
            bail!(
                "{} exited early{}",
                browser.name,
                crate::launch::log_tail(log)
            );
        }
        let report = tandem_memory::measure(pid).context("measuring")?;
        let elapsed = start.elapsed();
        let secs = elapsed.as_secs();
        let renderers = report.role(Role::Renderer).count;
        samples.push(Sample {
            secs,
            total: report.total(),
            renderers,
            browser: report.role(Role::Browser).footprint,
            renderer: report.role(Role::Renderer).footprint,
            gpu: report.role(Role::Gpu).footprint,
            utility: report.role(Role::Utility).footprint,
            largest_renderer: report
                .processes
                .iter()
                .filter(|p| p.role == Role::Renderer)
                .map(|p| p.usage.footprint)
                .max()
                .unwrap_or(0),
        });
        let at_mark = next_mark.next_if(|m| m.secs <= secs);
        if at_mark.is_some() || elapsed >= printed + PROGRESS {
            printed = elapsed;
            writeln!(
                out,
                "  {:<10} run {run}  {:>6}  {:>11}  {renderers} renderers  {}",
                browser.name,
                clock(secs),
                format::megabytes(report.total()),
                at_mark.map_or("", |m| m.label.as_str()),
            )?;
        }
        if elapsed >= schedule.length() {
            break report;
        }
    };
    Ok(RunResult {
        browser: browser.name.clone(),
        run,
        marks: measure(&samples, &marks),
        samples,
        last,
        viewport: None,
        visible_pages: None,
        sites: Vec::new(),
        day: None,
        reliefs: Vec::new(),
    })
}

/// The renderers with sites in the newest sample tandem kept in `profile`.
fn renderer_sites(profile: &Path) -> Vec<TopProcess> {
    let dir = tandem_memory::history::dir_in(profile);
    let samples = tandem_memory::history::read(&dir, 0).unwrap_or_default();
    samples.last().map_or_else(Vec::new, |s| {
        s.top
            .iter()
            .filter(|p| p.role == Role::Renderer && !p.hosts().is_empty())
            .cloned()
            .collect()
    })
}

/// The cache reliefs tandem noted in `profile`.
fn reliefs(profile: &Path) -> Vec<Note> {
    let dir = tandem_memory::history::dir_in(profile);
    let mut notes = tandem_memory::history::read_notes(&dir, 0).unwrap_or_default();
    notes.retain(|n| matches!(n, Note::Relief { .. }));
    notes
}

/// One line of the largest renderers and their sites.
fn print_sites(out: &mut impl std::io::Write, sites: &[TopProcess]) -> std::io::Result<()> {
    if sites.is_empty() {
        return Ok(());
    }
    let list: Vec<String> = sites
        .iter()
        .map(|p| format!("{} {} MB", p.hosts(), p.mb))
        .collect();
    writeln!(out, "  largest renderers: {}", list.join(", "))
}

/// The most common viewport, the largest on a tie. Pages in background tabs
/// report the same window, so one size dominates.
fn typical(sizes: &[(u32, u32)]) -> Option<(u32, u32)> {
    sizes
        .iter()
        .copied()
        .max_by_key(|s| (sizes.iter().filter(|t| *t == s).count(), s.0 * s.1))
}

/// `m:ss` since the start.
fn clock(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(totals: &[u64]) -> Vec<Sample> {
        totals
            .iter()
            .enumerate()
            .map(|(i, &total)| Sample {
                secs: (i as u64 + 1) * 5,
                total,
                renderers: 1,
                browser: 0,
                renderer: 0,
                gpu: 0,
                utility: 0,
                largest_renderer: 0,
            })
            .collect()
    }

    fn mark(secs: u64) -> Mark {
        Mark {
            label: format!("at {secs}"),
            tabs: 1,
            secs,
        }
    }

    #[test]
    fn a_mark_takes_the_median_of_the_samples_before_it() {
        // Samples at 5, 10, 15, 20, 25 and 30 s.
        let s = samples(&[900, 100, 300, 200, 700, 800]);
        let m = measure(&s, &[mark(20), mark(30), mark(7)]);
        assert_eq!(m[0].total, 200);
        assert_eq!(m[1].total, 700);
        assert_eq!(m[2].total, 900);
    }

    #[test]
    fn a_mark_before_any_sample_is_zero() {
        assert_eq!(measure(&samples(&[5]), &[mark(1)])[0].total, 0);
    }

    #[test]
    fn the_typical_viewport_is_the_most_common() {
        assert_eq!(typical(&[]), None);
        assert_eq!(typical(&[(10, 10), (20, 5), (10, 10)]), Some((10, 10)));
    }

    #[test]
    fn the_clock_reads_minutes_and_seconds() {
        assert_eq!(clock(65), "1:05");
        assert_eq!(clock(1805), "30:05");
    }
}
