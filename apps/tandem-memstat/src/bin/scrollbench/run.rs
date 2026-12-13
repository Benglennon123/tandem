//! One run of one browser: start it on a fresh profile with its window on screen,
//! open the probe pages one by one, each in front, collect what each page's probe
//! reports, and quit.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use serde::{Deserialize, Serialize};
use tandem_memstat::browser::{Browser, Kind, Show};
use tandem_memstat::fixtures::{self, PageReport};
use tandem_memstat::open::{self, Driver};
use tandem_memstat::schedule::Schedule;

/// The phases the probe measures, in order. `done` follows the last.
pub(crate) const PHASES: [&str; 3] = ["idle", "script", "smooth"];

/// Slack after the last page should have finished, before the run gives up on it.
const SLACK: Duration = Duration::from_secs(20);

/// What one page's probe reported: each phase's frames as it sent them.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct PageFrames {
    /// The page's host, such as `wiki.localhost:8080`.
    pub(crate) host: String,
    /// Each phase's frames, as [`crate::frames::parse`] reads them.
    pub(crate) phases: BTreeMap<String, String>,
    /// Whether the probe finished every phase.
    pub(crate) done: bool,
}

/// One run of one browser.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct RunResult {
    /// The browser's name.
    pub(crate) browser: String,
    /// Its version.
    pub(crate) version: String,
    /// Which run, from 1.
    pub(crate) run: usize,
    /// Every page that reported, in the order it first did.
    pub(crate) pages: Vec<PageFrames>,
    /// Pages that never finished.
    pub(crate) missing: Vec<String>,
}

/// Runs `browser` once over `urls`, each in front for `dwell`.
pub(crate) fn run_once(
    browser: &Browser,
    urls: &[String],
    run: usize,
    dwell: Duration,
    show: Show,
) -> anyhow::Result<RunResult> {
    let dir = tempfile::Builder::new()
        .prefix("tandem-scrollbench-")
        .tempdir()
        .context("making a profile dir")?;
    let driver = match browser.kind {
        Kind::Tandem => None,
        Kind::Chromium => Some(Driver::Devtools(open::free_port()?)),
        Kind::Gecko => Some(Driver::Bidi(open::free_port()?)),
    };
    let schedule = Schedule {
        dwell,
        steps: vec![urls.len()],
        hold: SLACK,
        idle: Vec::new(),
        interval: Duration::from_secs(60),
    };
    let name = browser.process_name()?;
    let mut launch = browser.launch(dir.path(), urls, &schedule, driver)?;
    launch.show = show;
    fixtures::take_reports();
    let log = dir.path().join("browser.log");
    let pid = tandem_memstat::launch::start(browser, &launch, &log)
        .with_context(|| format!("starting {}", browser.name))?;
    tracing::info!(browser = %browser.name, run, pid, "started");

    let stop = Arc::new(AtomicBool::new(false));
    let opener = driver.map(|driver| {
        let rest = urls[1..].to_vec();
        let gaps = vec![dwell; rest.len()];
        let stop = Arc::clone(&stop);
        // Each tab comes to the front of the window without activating the
        // browser, so it never takes focus from the human.
        std::thread::spawn(move || open::open_tabs(driver, &rest, &gaps, &stop, false))
    });
    let deadline = Instant::now() + dwell * u32::try_from(urls.len()).unwrap_or(u32::MAX) + SLACK;
    let collected = collect(urls.len(), deadline, pid, &name);
    stop.store(true, Ordering::Relaxed);
    if let Some(opener) = opener {
        match opener.join() {
            Ok(Err(error)) => tracing::warn!(error = format!("{error:#}"), "tabs stopped opening"),
            Err(_) => tracing::warn!("the tab opener panicked"),
            Ok(Ok(())) => {}
        }
    }
    let tree: Vec<(i32, String)> = tandem_memory::measure(pid)
        .map(|t| {
            t.processes
                .iter()
                .map(|p| (p.pid, p.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    tandem_memstat::launch::quit(pid, &name, &tree);
    let pages = collected?;
    let missing = urls
        .iter()
        .filter_map(|u| host(u))
        .filter(|h| {
            !pages
                .iter()
                .any(|p| p.done && p.host.split(':').next() == Some(*h))
        })
        .map(str::to_owned)
        .collect();
    Ok(RunResult {
        browser: browser.name.clone(),
        version: browser.version.clone(),
        run,
        pages,
        missing,
    })
}

/// Gathers probe reports until `pages` pages are done or `deadline` passes.
fn collect(
    pages: usize,
    deadline: Instant,
    pid: i32,
    name: &str,
) -> anyhow::Result<Vec<PageFrames>> {
    let mut all: Vec<PageFrames> = Vec::new();
    loop {
        absorb(&mut all, fixtures::take_reports());
        if all.iter().filter(|p| p.done).count() >= pages || Instant::now() >= deadline {
            return Ok(all);
        }
        if !tandem_memstat::launch::alive(pid, name) {
            bail!("the browser exited early");
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Adds the probe's reports to the pages they came from.
fn absorb(pages: &mut Vec<PageFrames>, reports: Vec<PageReport>) {
    for report in reports {
        let PageReport::Scroll {
            host,
            phase,
            frames,
        } = report
        else {
            continue;
        };
        let at = match pages.iter().position(|p| p.host == host) {
            Some(at) => at,
            None => {
                pages.push(PageFrames {
                    host,
                    ..PageFrames::default()
                });
                pages.len() - 1
            }
        };
        if phase == "done" {
            pages[at].done = true;
        } else if PHASES.contains(&phase.as_str()) {
            pages[at].phases.insert(phase, frames);
        }
    }
}

/// The host of `url` without its port, such as `wiki.localhost`.
fn host(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    rest.split(['/', '?', ':']).next()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scroll(host: &str, phase: &str, frames: &str) -> PageReport {
        PageReport::Scroll {
            host: host.into(),
            phase: phase.into(),
            frames: frames.into(),
        }
    }

    #[test]
    fn reports_gather_by_page_and_phase() {
        let mut pages = Vec::new();
        absorb(
            &mut pages,
            vec![
                scroll("a:1", "idle", "833"),
                PageReport::Visibility {
                    host: "a:1".into(),
                    state: "visible".into(),
                },
                scroll("b:1", "idle", "834"),
                scroll("a:1", "script", "833,-833"),
                scroll("a:1", "bogus", "1"),
                scroll("a:1", "done", ""),
            ],
        );
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].host, "a:1");
        assert!(pages[0].done && !pages[1].done);
        assert_eq!(pages[0].phases.len(), 2);
        assert_eq!(pages[0].phases["script"], "833,-833");
    }

    #[test]
    fn hosts_drop_the_port() {
        assert_eq!(
            host("http://wiki.localhost:81/article.html?probe=scroll"),
            Some("wiki.localhost")
        );
        assert_eq!(host("nope"), None);
    }
}
