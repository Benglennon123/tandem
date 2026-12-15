//! One run of one scenario: start a browser on a fresh profile, open the pages
//! one by one, minimize it if the scenario says, let it settle, then read its
//! counters through the measuring window and quit it.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use serde::Serialize;
use tandem_energy::window::{ProcessRate, Rate};
use tandem_energy::{RoleRate, Window};
use tandem_memstat::browser::{Browser, Kind, Launch};
use tandem_memstat::fixtures::{self, PageReport};
use tandem_memstat::open::{self, Driver};
use tandem_memstat::schedule::Schedule;

use crate::scenario::{Scenario, WindowState};

/// How long each tab is in front before the next opens.
pub(crate) const DWELL: Duration = Duration::from_secs(2);
/// tandem samples its memory once a minute, as it ships. The memory benchmark
/// samples faster, which would add wakeups only tandem has.
const MEMORY_SAMPLE: Duration = Duration::from_secs(60);
/// Switches every Chromium browser, tandem included, gets while its window is
/// meant to be shown. The window is off screen, so it never covers the human's
/// work. Chromium counts an off screen window as hidden, and would stop painting
/// the front tab and throttle it. These keep it working as on screen. The
/// occluded window switch is already there from the launcher.
const SHOWN_SWITCHES: &[&str] = &[
    "--disable-renderer-backgrounding",
    "--disable-background-timer-throttling",
];

/// Time after the last tab before the window minimizes. tandem paces its launch
/// tabs from after its own start, which takes a few seconds, and a tab opened
/// into a minimized tandem window stays visible.
const LATE_TABS: Duration = Duration::from_secs(15);
/// Processes kept per run, most energy first.
const TOP: usize = 12;

/// How long each part of a run takes.
#[derive(Debug, Clone, Copy, Serialize)]
pub(crate) struct Timing {
    /// From the last tab, or the minimize, to the start of the window.
    pub(crate) settle: Duration,
    /// The window the counters are read over.
    pub(crate) measure: Duration,
    /// Time between readings.
    pub(crate) interval: Duration,
}

/// What one run measured.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct RunResult {
    /// The browser's name.
    pub(crate) browser: String,
    /// The scenario's name.
    pub(crate) scenario: String,
    /// Which run this was, from 1.
    pub(crate) run: usize,
    /// Seconds the window covered.
    pub(crate) secs: f64,
    /// The whole tree.
    pub(crate) total: Rate,
    /// Each role.
    pub(crate) roles: Vec<RoleRate>,
    /// The processes that used the most.
    pub(crate) top: Vec<ProcessRate>,
    /// What the front page last said of itself: `visible` or `hidden`.
    pub(crate) front: Option<String>,
    /// Every state the front page reported, in order.
    pub(crate) front_states: Vec<String>,
    /// Pages whose last report was `visible` when the window closed. One in a
    /// shown window, none in a minimized one. More means a browser painted tabs
    /// nobody could see.
    pub(crate) visible_pages: usize,
    /// The median frame rate a scrolling page reported.
    pub(crate) fps: Option<u32>,
    /// Every host that reported, so a blocked frame shows.
    pub(crate) hosts: Vec<String>,
}

impl RunResult {
    /// One role's rate, zero if it did not run.
    pub(crate) fn role(&self, role: tandem_energy::Role) -> Rate {
        self.roles
            .iter()
            .find(|r| r.role == role)
            .map_or(Rate::default(), |r| r.rate)
    }
}

/// Runs `scenario` once in `browser`, with its pages' `{port}` already filled in.
pub(crate) fn run_once(
    browser: &Browser,
    scenario: &Scenario,
    urls: &[String],
    run: usize,
    timing: Timing,
    out: &mut impl std::io::Write,
) -> anyhow::Result<RunResult> {
    let dir = tempfile::Builder::new()
        .prefix("tandem-energybench-")
        .tempdir()
        .context("making a profile dir")?;
    let driver = match browser.kind {
        Kind::Tandem => None,
        Kind::Chromium => Some(Driver::Devtools(open::free_port()?)),
        Kind::Gecko => Some(Driver::Bidi(open::free_port()?)),
        Kind::Ardia => bail!("{} runs only in tandem-membench", browser.name),
    };
    if scenario.window == WindowState::Minimized && browser.kind == Kind::Gecko {
        bail!("Firefox and Zen cannot be minimized from outside, so they skip it");
    }
    let tabs = urls.len();
    let opened_at = DWELL * u32::try_from(tabs).unwrap_or(u32::MAX) + LATE_TABS;
    let schedule = schedule(scenario, tabs, timing);
    let mut browser = browser.clone();
    if browser.kind == Kind::Tandem {
        // Off screen, as Chrome's window, never in front of the human's.
        browser.env.push("TANDEM_BENCH_OFF_SCREEN=1".into());
    }
    if browser.kind == Kind::Tandem && scenario.window == WindowState::Minimized {
        // tandem minimizes itself at the same point the benchmark minimizes the
        // others over DevTools.
        browser.env.push(format!(
            "TANDEM_BENCH_MINIMIZE_SECS={}",
            opened_at.as_secs()
        ));
    }
    let name = browser.process_name()?;
    let mut launch = browser.launch(dir.path(), urls, &schedule, driver.as_ref())?;
    match (scenario.window, browser.kind) {
        (WindowState::Shown, kind) => add_switches(&mut launch, kind, SHOWN_SWITCHES),
        // Minimized, each browser runs as a person's would. Chrome keeps the
        // occluded window switch: without it, every tab opened into a window it
        // counts as covered stays visible, so all 20 paint, which a person who
        // opened them in front never sees. Chrome still hides a minimized page.
        // tandem hides a minimized page only through Chromium's occlusion
        // tracking, which that switch turns off, so it runs as it ships.
        (WindowState::Minimized, Kind::Tandem) => launch.let_windows_hide(),
        (WindowState::Minimized, _) => {}
    }
    if browser.kind == Kind::Chromium {
        let (x, y) = open::OFF_SCREEN;
        add_switches(
            &mut launch,
            browser.kind,
            &[&format!("--window-position={x},{y}")],
        );
    }
    fixtures::take_reports();
    let log = dir.path().join("browser.log");
    let pid = tandem_memstat::launch::start(&browser, &launch, &log)
        .with_context(|| format!("starting {}", browser.name))?;
    let started = Instant::now();
    tracing::info!(browser = %browser.name, scenario = scenario.name, run, pid, "started");

    let result = drive(
        (pid, &name),
        scenario,
        urls,
        driver,
        (started, opened_at, timing),
    );
    let tree: Vec<(i32, String)> = tandem_memory::measure(pid)
        .map(|t| {
            t.processes
                .iter()
                .map(|p| (p.pid, p.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    // Read before quitting: tandem hides its windows as it quits, and its pages
    // would report that.
    let reports = fixtures::take_reports();
    tandem_memstat::launch::quit(pid, &name, &tree);
    let (window, opened) = result?;
    let total = window.total();
    writeln!(
        out,
        "  {:<12} {:<11} run {run}  {:>8.1} mW  {:>6.2}% CPU  {:>7.1} wakeups/s",
        browser.name, scenario.name, total.milliwatts, total.cpu_percent, total.wakeups_per_sec
    )?;
    let front_host = urls.last().and_then(|u| crate::scenario::host(u));
    Ok(RunResult {
        browser: browser.name.clone(),
        scenario: scenario.name.to_owned(),
        run,
        secs: window.secs(),
        total: window.total(),
        roles: window.by_role(),
        top: window.top(TOP),
        front: front_state(&reports, front_host),
        front_states: front_states(&reports, front_host),
        visible_pages: visible_pages(&reports),
        fps: median_fps(&reports),
        hosts: hosts(&reports, opened),
    })
}

/// The schedule the launcher reads: tabs `DWELL` apart, then one hold. tandem
/// counts as in front until the hold ends, so for a shown window it acts in
/// front the whole run, as a person's browser in front would. For a minimized
/// one the hold ends at the minimize, after which tandem acts as in the
/// background, as it would.
fn schedule(scenario: &Scenario, tabs: usize, timing: Timing) -> Schedule {
    let hold = match scenario.window {
        WindowState::Shown => timing.settle + timing.measure + Duration::from_secs(60),
        WindowState::Minimized => Duration::ZERO,
    };
    Schedule {
        dwell: DWELL,
        steps: vec![tabs],
        hold,
        idle: Vec::new(),
        interval: MEMORY_SAMPLE,
    }
}

/// Opens the tabs, minimizes if asked, settles, then reads the window. Returns
/// the window and whether every tab opened.
fn drive(
    (pid, name): (i32, &str),
    scenario: &Scenario,
    urls: &[String],
    driver: Option<Driver>,
    (started, opened_at, timing): (Instant, Duration, Timing),
) -> anyhow::Result<(Window, bool)> {
    let opener = driver.clone().map(|driver| {
        let rest = urls[1..].to_vec();
        let gaps = vec![DWELL; rest.len()];
        // Never stopped: the run waits for every tab.
        let stop = Arc::new(AtomicBool::new(false));
        std::thread::spawn(move || {
            // Chrome may clamp `--window-position` on screen. Move it away first.
            match open::keep_off_screen(&driver, &stop) {
                Ok(at) => tracing::info!(?at, "window kept off screen"),
                Err(error) => tracing::warn!(error = format!("{error:#}"), "window not moved"),
            }
            // New tabs come to the front of the window without activating it,
            // so the browser never comes in front of the human's work.
            open::open_tabs(&driver, &rest, &gaps, &stop, false)
        })
    });
    wait(started + opened_at, pid, name)?;
    let mut opened = true;
    if let Some(opener) = opener {
        match opener.join() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::warn!(error = format!("{error:#}"), "tabs stopped opening");
                opened = false;
            }
            Err(_) => opened = false,
        }
    }
    if scenario.window == WindowState::Minimized
        && let Some(driver) = &driver
    {
        open::minimize(driver).context("minimizing")?;
    }
    let begin = Instant::now() + timing.settle;
    wait(begin, pid, name)?;
    let mut window = Window::default();
    let mut last = (
        Instant::now(),
        tandem_energy::snapshot(pid).context("reading")?,
    );
    let end = last.0 + timing.measure;
    while last.0 < end {
        let next = (last.0 + timing.interval).min(end);
        wait(next, pid, name)?;
        let now = (
            Instant::now(),
            tandem_energy::snapshot(pid).context("reading")?,
        );
        window.add(&last.1, &now.1, now.0.duration_since(last.0).as_secs_f64());
        last = now;
    }
    Ok((window, opened))
}

/// Adds Chromium switches: arguments before the first URL for a Chromium browser,
/// `TANDEM_CHROMIUM_SWITCHES` for tandem.
fn add_switches(launch: &mut Launch, kind: Kind, switches: &[&str]) {
    match kind {
        Kind::Tandem => {
            let added = switches.join(" ");
            match launch
                .env
                .iter_mut()
                .find(|v| v.starts_with("TANDEM_CHROMIUM_SWITCHES="))
            {
                Some(var) => {
                    var.push(' ');
                    var.push_str(&added);
                }
                None => launch.env.push(format!("TANDEM_CHROMIUM_SWITCHES={added}")),
            }
        }
        Kind::Chromium => {
            let at = launch
                .args
                .iter()
                .position(|a| !a.starts_with("--"))
                .unwrap_or(launch.args.len());
            for (i, s) in switches.iter().enumerate() {
                launch.args.insert(at + i, (*s).to_owned());
            }
        }
        Kind::Gecko | Kind::Ardia => {}
    }
}

/// Sleeps until `when`, failing if the browser exits first.
fn wait(when: Instant, pid: i32, name: &str) -> anyhow::Result<()> {
    loop {
        if !tandem_memstat::launch::alive(pid, name) {
            bail!("the browser exited early");
        }
        let now = Instant::now();
        if now >= when {
            return Ok(());
        }
        std::thread::sleep((when - now).min(Duration::from_secs(1)));
    }
}

/// The front page's last visibility report.
fn front_state(reports: &[PageReport], front: Option<&str>) -> Option<String> {
    reports.iter().rev().find_map(|r| match r {
        PageReport::Visibility { host, state } if Some(host.as_str()) == front => {
            Some(state.clone())
        }
        _ => None,
    })
}

/// How many pages last said they were visible.
fn visible_pages(reports: &[PageReport]) -> usize {
    let mut last: std::collections::BTreeMap<&str, &str> = std::collections::BTreeMap::new();
    for r in reports {
        if let PageReport::Visibility { host, state } = r {
            last.insert(host, state);
        }
    }
    last.values().filter(|s| **s == "visible").count()
}

/// Every state the front page reported, in order.
fn front_states(reports: &[PageReport], front: Option<&str>) -> Vec<String> {
    reports
        .iter()
        .filter_map(|r| match r {
            PageReport::Visibility { host, state } if Some(host.as_str()) == front => {
                Some(state.clone())
            }
            _ => None,
        })
        .collect()
}

/// The median of every frame rate reported.
fn median_fps(reports: &[PageReport]) -> Option<u32> {
    let mut all: Vec<u32> = reports
        .iter()
        .filter_map(|r| match r {
            PageReport::Frames { fps, .. } => Some(*fps),
            PageReport::Visibility { .. } | PageReport::Scroll { .. } => None,
        })
        .collect();
    all.sort_unstable();
    all.get(all.len() / 2).copied()
}

/// Every host that reported, sorted. Empty with a warning if tabs did not open.
fn hosts(reports: &[PageReport], opened: bool) -> Vec<String> {
    if !opened {
        tracing::warn!("not every tab opened");
    }
    let mut all: Vec<String> = reports
        .iter()
        .map(|r| match r {
            PageReport::Visibility { host, .. }
            | PageReport::Frames { host, .. }
            | PageReport::Scroll { host, .. } => host.clone(),
        })
        .collect();
    all.sort();
    all.dedup();
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visibility(host: &str, state: &str) -> PageReport {
        PageReport::Visibility {
            host: host.into(),
            state: state.into(),
        }
    }

    #[test]
    fn switches_go_before_the_first_url_or_into_tandems_variable() {
        let mut chrome = Launch {
            env: Vec::new(),
            args: vec!["--a".into(), "http://x/".into()],
            show: Default::default(),
        };
        add_switches(&mut chrome, Kind::Chromium, &["--b", "--c"]);
        assert_eq!(chrome.args, ["--a", "--b", "--c", "http://x/"]);
        let mut tandem = Launch {
            env: vec!["TANDEM_CHROMIUM_SWITCHES=--a".into()],
            args: Vec::new(),
            show: Default::default(),
        };
        add_switches(&mut tandem, Kind::Tandem, &["--b"]);
        assert_eq!(tandem.env, ["TANDEM_CHROMIUM_SWITCHES=--a --b"]);
    }

    #[test]
    fn the_front_state_is_the_front_pages_last() {
        let reports = [
            visibility("a:1", "visible"),
            visibility("b:1", "visible"),
            visibility("a:1", "hidden"),
            visibility("b:1", "hidden"),
            visibility("a:1", "visible"),
        ];
        assert_eq!(
            front_state(&reports, Some("b:1")).as_deref(),
            Some("hidden")
        );
        assert_eq!(front_state(&reports, Some("c:1")), None);
        assert_eq!(visible_pages(&reports), 1);
    }

    #[test]
    fn frame_rates_take_the_median_and_hosts_are_unique() {
        let frames = |fps| PageReport::Frames {
            host: "w:1".into(),
            fps,
        };
        let reports = [
            frames(60),
            frames(120),
            frames(118),
            visibility("a:1", "visible"),
        ];
        assert_eq!(median_fps(&reports), Some(118));
        assert_eq!(median_fps(&[]), None);
        assert_eq!(hosts(&reports, true), ["a:1", "w:1"]);
    }

    #[test]
    fn a_shown_window_keeps_tandem_in_front_and_a_minimized_one_lets_go() -> anyhow::Result<()> {
        let timing = Timing {
            settle: Duration::from_secs(60),
            measure: Duration::from_secs(180),
            interval: Duration::from_secs(5),
        };
        let idle = crate::scenario::scenario("idle", None)?;
        let shown = schedule(&idle, 20, timing);
        assert_eq!(shown.idle_starts(), 40 + 300);
        assert_eq!(shown.interval, MEMORY_SAMPLE);
        let background = crate::scenario::scenario("background", None)?;
        let away = schedule(&background, 20, timing);
        assert_eq!(away.idle_starts(), 40);
        assert_eq!(away.gaps().len(), 19);
        Ok(())
    }
}
