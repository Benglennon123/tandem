//! One run of one browser: start it on a fresh profile with its window on screen,
//! open the probe pages one by one, each in front, collect what each page's probe
//! reports, and quit. With blank tiles on, each page is then fast scrolled
//! over DevTools, see [`crate::checker`].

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

use crate::checker::{self, PageTiles};

/// The phases the probe measures, in order. `done` follows the last.
pub(crate) const PHASES: [&str; 3] = ["idle", "script", "smooth"];

/// Slack after the last page should have finished, before the run gives up on it.
const SLACK: Duration = Duration::from_secs(20);

/// The query that loads the frame probe. A page without it, such as a live
/// article, only gets the fast scrolls.
const PROBE: &str = "probe=scroll";

/// How long a page without the probe settles after its tab appears, before
/// its fast scrolls.
const LIVE_SETTLE: Duration = Duration::from_secs(8);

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
    /// Each page's fast scrolls, when blank tiles were on.
    #[serde(default)]
    pub(crate) tiles: Vec<PageTiles>,
}

/// Runs `browser` once over `urls`, each in front for `dwell`. With `blank`,
/// each page is also fast scrolled once its probe finished, and `dwell` must
/// leave time for it.
pub(crate) fn run_once(
    browser: &Browser,
    urls: &[String],
    run: usize,
    dwell: Duration,
    show: Show,
    blank: bool,
) -> anyhow::Result<RunResult> {
    let dir = tempfile::Builder::new()
        .prefix("tandem-scrollbench-")
        .tempdir()
        .context("making a profile dir")?;
    let mut browser = browser.clone();
    let (driver, devtools) = match browser.kind {
        // tandem paces its own tabs. Its DevTools port is only for the fast
        // scrolls.
        Kind::Tandem if blank => {
            let port = open::free_port()?;
            let switch = format!("--remote-debugging-port={port}");
            browser.switches = Some(match browser.switches.take() {
                Some(variant) => format!("{variant} {switch}"),
                None => switch,
            });
            (None, Some(port))
        }
        Kind::Tandem => (None, None),
        Kind::Chromium => {
            let port = open::free_port()?;
            (Some(Driver::Devtools(port)), blank.then_some(port))
        }
        Kind::Gecko => {
            if blank {
                tracing::warn!(browser = %browser.name, "no blank tile count outside Chromium");
            }
            (Some(Driver::Bidi(open::free_port()?)), None)
        }
        Kind::Ardia => bail!("{} runs only in tandem-membench", browser.name),
    };
    let browser = &browser;
    let schedule = Schedule {
        dwell,
        steps: vec![urls.len()],
        hold: SLACK,
        idle: Vec::new(),
        interval: Duration::from_secs(60),
    };
    let name = browser.process_name()?;
    let mut launch = browser.launch(dir.path(), urls, &schedule, driver.as_ref())?;
    launch.show = show;
    fixtures::take_reports();
    let log = dir.path().join("browser.log");
    let pid = tandem_memstat::launch::start(browser, &launch, &log)
        .with_context(|| format!("starting {}", browser.name))?;
    tracing::info!(browser = %browser.name, run, pid, "started");

    let stop = Arc::new(AtomicBool::new(false));
    let place = if show == Show::Front {
        open::Place::Front
    } else {
        open::Place::Behind
    };
    let opener = driver.map(|driver| {
        let first = usize::from(!driver.opens_first_tab());
        let rest = urls[first..].to_vec();
        let mut gaps = vec![dwell; rest.len()];
        if let Some(gap) = gaps.first_mut().filter(|_| first == 0) {
            *gap = Duration::ZERO;
        }
        let stop = Arc::clone(&stop);
        // Each tab comes to the front of the window without activating the
        // browser, so it never takes focus from the human.
        std::thread::spawn(move || open::open_tabs(&driver, &rest, &gaps, &stop, place))
    });
    let deadline = Instant::now() + dwell * u32::try_from(urls.len()).unwrap_or(u32::MAX) + SLACK;
    let collected = collect(urls, devtools, deadline, pid, &name);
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
    let (pages, tiles) = collected?;
    let missing = urls
        .iter()
        .filter(|u| u.contains(PROBE))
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
        tiles,
    })
}

/// Gathers probe reports until every page with the probe is done, and fast
/// scrolls each page in turn when `devtools` is given, until `deadline`.
fn collect(
    urls: &[String],
    devtools: Option<u16>,
    deadline: Instant,
    pid: i32,
    name: &str,
) -> anyhow::Result<(Vec<PageFrames>, Vec<PageTiles>)> {
    let probed = urls.iter().filter(|u| u.contains(PROBE)).count();
    let mut all: Vec<PageFrames> = Vec::new();
    let mut tiles = Vec::new();
    // The next page to fast scroll, and when its tab first showed up.
    let mut next = if devtools.is_some() { 0 } else { urls.len() };
    let mut seen: Option<Instant> = None;
    loop {
        absorb(&mut all, fixtures::take_reports());
        if let (Some(port), Some(url)) = (devtools, urls.get(next))
            && ready(port, url, &all, &mut seen)
        {
            let host = host(url).unwrap_or_default();
            match checker::check(port, host) {
                Ok(page) => {
                    tracing::info!(host, tiles = ?page.tiles, "fast scrolled");
                    tiles.push(page);
                }
                Err(error) => {
                    tracing::warn!(host, error = format!("{error:#}"), "fast scroll failed");
                }
            }
            next += 1;
            seen = None;
        }
        let done = all.iter().filter(|p| p.done).count() >= probed && next >= urls.len();
        if done || Instant::now() >= deadline {
            return Ok((all, tiles));
        }
        if !tandem_memstat::launch::alive(pid, name) {
            bail!("the browser exited early");
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Whether `url` is ready for its fast scrolls: its probe finished, or, for a
/// page without the probe, its tab has been open for [`LIVE_SETTLE`].
fn ready(port: u16, url: &str, pages: &[PageFrames], seen: &mut Option<Instant>) -> bool {
    let Some(want) = host(url) else {
        return true;
    };
    if url.contains(PROBE) {
        return pages
            .iter()
            .any(|p| p.done && p.host.split(':').next() == Some(want));
    }
    if seen.is_none()
        && tandem_memstat::cdp::pages(port)
            .is_ok_and(|tabs| tabs.iter().any(|t| host(&t.url) == Some(want)))
    {
        *seen = Some(Instant::now());
    }
    seen.is_some_and(|at| at.elapsed() >= LIVE_SETTLE)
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
pub(crate) fn host(url: &str) -> Option<&str> {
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
