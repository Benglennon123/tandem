//! One run: launch a browser in the background on a fresh profile, visit every
//! site in one tab, time each navigation, sample the process tree's memory,
//! then quit with SIGTERM.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use tandem_memstat::browser::{Browser, Kind};
use tandem_memstat::cdp::{self, Page};
use tandem_memstat::launch;
use tandem_memstat::schedule::Schedule;

use crate::hands::{Chrome, Hands, Tandem};
use crate::pointer::{Point, Rng};
use crate::record::{Ahead, Memory, Nav, Run, Served, Source};
use crate::sites::Site;
use crate::{app, drive, open, orphans, replay, tabs, timing, walk};

/// Switches every browser gets, tandem through `TANDEM_CHROMIUM_SWITCHES`: no
/// throttling of a window the human's covers, as the shared rules ask.
const SWITCHES: [&str; 2] = [
    "--disable-renderer-backgrounding",
    "--disable-background-timer-throttling",
];

/// The instant driver's socket in tandem's run folder.
const DRIVER_SOCKET: &str = "driver.sock";

/// How long the browser gets to show its first tab.
const FIRST_TAB_WAIT: Duration = Duration::from_secs(20);

/// What a run needs besides the browser.
pub(crate) struct Plan<'a> {
    /// The sites, in order.
    pub(crate) sites: &'a [Site],
    /// Switches that send every request to the replay server, if replaying.
    pub(crate) replay_switches: Vec<String>,
    /// Where logs go.
    pub(crate) log_dir: &'a std::path::Path,
    /// Keep the log of a run that went well too.
    pub(crate) keep_logs: bool,
    /// Run the tab phase, on the sites after the first.
    pub(crate) tabs: bool,
    /// Sites in the tab phase, at most.
    pub(crate) tab_sites: usize,
    /// Step back after each unloaded return. See `tabs.rs`.
    pub(crate) back_after_return: bool,
    /// Rest on an unloaded tab's row before returning to it. See `hands.rs`.
    pub(crate) row_hover: bool,
    /// Run the link phase.
    pub(crate) links: bool,
    /// Run the history walk, after the link phase. See `walk.rs`.
    pub(crate) walk: bool,
    /// The app phase's sites, last of all, if it runs. See `app.rs`.
    pub(crate) apps: &'a [app::AppSite],
    /// A history file each tandem profile starts with a copy of.
    pub(crate) seed_history: Option<&'a std::path::Path>,
    /// The seed of a human pointer's paths, or `None` for the straight one.
    pub(crate) human: Option<u64>,
    /// Where to write a trace of each link click, if anywhere. See `trace.rs`.
    pub(crate) trace: Option<&'a std::path::Path>,
    /// The open benchmark, which then runs alone. See `open/`.
    pub(crate) open: Option<open::Plan<'a>>,
}

/// Where one run writes its link clicks' traces.
pub(crate) struct Traces {
    /// The browser's DevTools port.
    port: u16,
    /// The run's own folder.
    dir: std::path::PathBuf,
}

/// The pointer in the link phase.
struct Hand {
    /// The seed of a human pointer's paths, or `None` for the straight one.
    human: Option<u64>,
    /// Where a human pointer was left.
    at: Option<Point>,
}

/// Runs `browser` once over every site.
pub(crate) fn run(
    browser: &Browser,
    label: &str,
    round: usize,
    plan: &Plan<'_>,
) -> anyhow::Result<Run> {
    let started = Instant::now();
    // With only the app phase, the run starts on its first site.
    let only_app = !plan.tabs && !plan.links && !plan.walk;
    let first = match plan.apps.first() {
        _ if plan.open.is_some() => open::BETWEEN.to_owned(),
        Some(a) if only_app || plan.sites.is_empty() => a.start.clone(),
        _ => plan.sites.first().context("no sites")?.start.clone(),
    };
    let launched = drive::now_ms();
    let Started {
        pid,
        name,
        port,
        dir,
        browser,
    } = start(browser, &first, &plan.replay_switches, plan.seed_history)?;
    let log = dir.path().join("browser.log");
    let peak = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let sampler = spawn_sampler(pid, Arc::clone(&peak), Arc::clone(&stop));
    let hands: Box<dyn Hands> = match browser.kind {
        Kind::Tandem if plan.tabs || plan.walk => Box::new(Tandem::connect(
            &dir.path().join(DRIVER_SOCKET),
            plan.row_hover,
        )?),
        _ => Box::new(Chrome { port }),
    };
    let traces = match plan.trace {
        Some(root) => {
            let name: String = label
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            let dir = root.join(format!("{name}-r{round}"));
            std::fs::create_dir_all(&dir)?;
            Some(Traces { port, dir })
        }
        None => None,
    };
    let result = visit(port, plan, hands, launched, round, traces.as_ref());
    let end = tandem_memory::measure(pid).ok();
    let cpu = tandem_energy::snapshot(pid);
    let mut cpu_by_role_s = std::collections::BTreeMap::<String, f64>::new();
    for process in cpu.iter().flat_map(|s| &s.processes) {
        *cpu_by_role_s
            .entry(process.role.label().to_owned())
            .or_default() += process.counters.cpu_ns as f64 / 1e9;
    }
    let cpu_s = cpu_by_role_s.values().sum();
    stop.store(true, Ordering::Relaxed);
    let _ = sampler.join();
    let tree: Vec<(i32, String)> = end
        .as_ref()
        .map(|r| {
            r.processes
                .iter()
                .map(|p| (p.pid, p.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    launch::quit(pid, &name, &tree);
    if result.is_err() || plan.keep_logs {
        let _ = std::fs::create_dir_all(plan.log_dir);
        let _ = std::fs::copy(&log, plan.log_dir.join(format!("{label}-{round}.log")));
    }
    let (navs, launch_ms, ahead, app, open) = result?;
    let mb = |bytes: u64| bytes as f64 / 1_048_576.0;
    let end_mb = end.as_ref().map_or(0.0, |r| mb(r.total()));
    let end_by_role_mb = end
        .as_ref()
        .map(|r| {
            r.by_role()
                .into_iter()
                .map(|t| (t.role.label().to_owned(), mb(t.footprint)))
                .collect()
        })
        .unwrap_or_default();
    Ok(Run {
        label: label.to_owned(),
        browser: browser.name.clone(),
        env: browser.env.clone(),
        round,
        launch_ms,
        wall_ms: started.elapsed().as_secs_f64() * 1000.0,
        navs,
        memory: Memory {
            end_mb,
            peak_mb: mb(peak.load(Ordering::Relaxed)).max(end_mb),
            cpu_s,
            end_by_role_mb,
            cpu_by_role_s,
        },
        ahead,
        app,
        open,
    })
}

/// A browser started for a run.
pub(crate) struct Started {
    /// Its main process.
    pub(crate) pid: i32,
    /// Its process name.
    pub(crate) name: String,
    /// Its DevTools port.
    pub(crate) port: u16,
    /// Its profile and log, removed when dropped.
    pub(crate) dir: tempfile::TempDir,
    /// The browser as started, with the switches it got.
    pub(crate) browser: Browser,
}

/// Starts `browser` in the background on a fresh profile with DevTools on a
/// free port, showing `url`, with `switches` on top of the shared ones.
pub(crate) fn start(
    browser: &Browser,
    url: &str,
    switches: &[String],
    seed_history: Option<&std::path::Path>,
) -> anyhow::Result<Started> {
    let dir = tempfile::Builder::new().prefix(orphans::PREFIX).tempdir()?;
    let port = free_port()?;
    let mut extra: Vec<String> = SWITCHES.iter().map(|s| (*s).to_owned()).collect();
    extra.extend(switches.iter().cloned());
    let mut browser = browser.clone();
    match browser.kind {
        Kind::Tandem => {
            let socket = dir.path().join(DRIVER_SOCKET);
            browser
                .env
                .push(format!("TANDEM_INSTANT_DRIVER={}", socket.display()));
            // A variant's own switches, from `--ab`.
            extra.extend(browser.switches.take());
            extra.push(format!("--remote-debugging-port={port}"));
            extra.push("--remote-allow-origins=*".into());
            browser.switches = Some(extra.join(" "));
        }
        // Its window opens with `url` at launch, so the browser gets its port
        // here, not through a driver that would open the window itself.
        Kind::Chromium => extra.push(format!("--remote-debugging-port={port}")),
        Kind::Gecko => bail!("{} is not a Chromium browser", browser.name),
        Kind::Ardia => bail!("{} runs only in tandem-membench", browser.name),
    }
    let schedule = Schedule {
        dwell: Duration::ZERO,
        steps: vec![1],
        hold: Duration::from_secs(3600),
        idle: Vec::new(),
        interval: Duration::from_secs(60),
    };
    let mut launch_with = browser.launch(dir.path(), &[url.to_owned()], &schedule, None)?;
    launch_with.env.retain(|v| !v.ends_with('='));
    if let (Kind::Tandem, Some(from)) = (browser.kind, seed_history) {
        let visits = tandem_history::sequence::copy_into(from, &dir.path().join("profile"))
            .context("seeding the profile's history")?;
        tracing::info!(visits, "seeded the profile's history");
    }
    if browser.kind == Kind::Chromium {
        // Before the page to open, which comes last.
        let at = launch_with.args.len().saturating_sub(1);
        for (i, s) in extra.into_iter().enumerate() {
            launch_with.args.insert(at + i, s);
        }
    }
    let pid = launch::start(&browser, &launch_with, &dir.path().join("browser.log"))?;
    let name = browser.process_name()?;
    orphans::mark(dir.path(), pid, &name);
    Ok(Started {
        pid,
        name,
        port,
        dir,
        browser,
    })
}

/// Quits a started browser and every helper it has.
pub(crate) fn stop(started: &Started) {
    let tree: Vec<(i32, String)> = tandem_memory::measure(started.pid)
        .map(|r| {
            r.processes
                .iter()
                .map(|p| (p.pid, p.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    launch::quit(started.pid, &started.name, &tree);
}

/// Waits for the browser's first web page and connects to it.
pub(crate) fn first_page(port: u16) -> anyhow::Result<Page> {
    first_page_where(port, |url| url.starts_with("http"))
}

/// Waits for the browser's first page whose address `accept` takes, and
/// connects to it.
fn first_page_where(port: u16, accept: impl Fn(&str) -> bool) -> anyhow::Result<Page> {
    let deadline = Instant::now() + FIRST_TAB_WAIT;
    let target = loop {
        let found = cdp::pages(port).ok().and_then(|pages| {
            pages
                .into_iter()
                .find(|t| accept(&t.url) && !t.socket.is_empty())
        });
        if let Some(target) = found {
            break target;
        }
        if Instant::now() >= deadline {
            bail!("no web page appeared");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    Page::attach_tab(port, &target)
}

/// Samples the tree's memory every 250 ms, keeping the peak, until `stop`.
fn spawn_sampler(
    pid: i32,
    peak: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            if let Ok(report) = tandem_memory::measure(pid) {
                peak.fetch_max(report.total(), Ordering::Relaxed);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    })
}

/// What a visit found: the navigations, the first page's paint from launch,
/// what was loaded ahead in the first tab, the app phase's clicks and the open
/// benchmark's visits.
type Visited = (
    Vec<Nav>,
    Option<f64>,
    Ahead,
    Vec<app::AppNav>,
    Vec<open::Visit>,
);

/// Waits for the browser's first web page, then runs the tab phase on the
/// sites after the first, then visits every site in the first tab.
/// Returns the navigations, the time from launch to the first page's paint, and
/// the pages loaded ahead in the first tab.
fn visit(
    port: u16,
    plan: &Plan<'_>,
    mut hands: Box<dyn Hands>,
    launched: f64,
    round: usize,
    traces: Option<&Traces>,
) -> anyhow::Result<Visited> {
    if let Some(open) = &plan.open {
        let mut page = first_page_where(port, |url| url == open::BETWEEN)?;
        let (mut navs, mut visits) = (Vec::new(), Vec::new());
        open::run(&mut page, port, open, &mut navs, &mut visits)?;
        return Ok((navs, None, Ahead::default(), Vec::new(), visits));
    }
    let sites = plan.sites;
    let mut page = first_page(port)?;
    let first_id = cdp::pages(port)?
        .into_iter()
        .find(|t| t.url.starts_with("http"))
        .map(|t| t.id)
        .unwrap_or_default();
    drive::prepare(&mut page)?;
    let (shown, _, _) = drive::wait_shown(&mut page, launched)?;
    // The first page loaded before the probe was in it, so its paint is read
    // from the buffered entry, on the page's clock.
    let launch_ms = shown.map(|s| s.ms);
    drive::settle(&mut page);
    let mut navs = Vec::new();
    let mut ahead = Ahead::default();
    if plan.tabs {
        let tab_sites = &sites[1.min(sites.len())..sites.len().min(plan.tab_sites + 1)];
        if let Err(error) = tabs::run(
            hands.as_mut(),
            port,
            tab_sites,
            plan.back_after_return,
            &mut navs,
        ) {
            tracing::warn!(error = %format!("{error:#}"), "tab phase failed");
        }
        hands.select(&sites[0].host(), &first_id)?;
        drive::settle(&mut page);
    }
    if plan.links {
        ahead = links(&mut page, plan, hands.as_mut(), round, &mut navs, traces)?;
    }
    if plan.walk
        && let Err(error) = walk::run(&mut page, hands.as_mut(), sites, &mut navs)
    {
        tracing::warn!(error = %format!("{error:#}"), "history walk failed");
    }
    let mut app_navs = Vec::new();
    if !plan.apps.is_empty() {
        app::run(&mut page, plan.apps, &mut app_navs);
    }
    Ok((navs, launch_ms, ahead, app_navs, Vec::new()))
}

/// The link phase: on each site, a link, back and forward, then the link again.
/// Returns what was loaded ahead.
fn links(
    page: &mut Page,
    plan: &Plan<'_>,
    hands: &mut dyn Hands,
    round: usize,
    navs: &mut Vec<Nav>,
    traces: Option<&Traces>,
) -> anyhow::Result<Ahead> {
    let sites = plan.sites;
    let mut ahead = Ahead::default();
    // Count only what the link phase loads ahead.
    let _ = drive::ahead_since(page);
    let mut hand = Hand {
        human: plan.human.map(|seed| seed + round as u64 - 1),
        at: None,
    };
    for (i, site) in sites.iter().enumerate() {
        if i > 0 {
            let input = drive::open(page, &site.start)?;
            let _ = drive::wait_shown(page, input)?;
            drive::settle(page);
        }
        // Count only what the site gets from the click on.
        let _ = replay::take_requests();
        let before = navs.len();
        let clicked = visit_site(page, site, &mut hand, navs, traces);
        ahead.prerenders_shown += navs[before..]
            .iter()
            .filter(|n| n.source == Source::Link && n.served == Some(Served::Ahead))
            .count();
        let requests = replay::take_requests();
        if let Some(clicked) = &clicked {
            ahead.add_click(
                requests.iter().map(|r| (r.url.as_str(), r.prefetch)),
                clicked,
            );
            // Its own requests are not the first click's to count.
            link_again(page, site, &mut hand, hands, navs);
            let _ = replay::take_requests();
        }
        ahead = ahead.plus(drive::ahead_since(page));
    }
    Ok(ahead)
}

/// How long a person reads the linked page before going back to click the
/// link again.
const READ: Duration = Duration::from_secs(1);

/// Clicks `site`'s link, with a human pointer seeded by `salt` if the hand is
/// human. Returns the address and the input time.
fn click(
    page: &mut Page,
    site: &Site,
    hand: &mut Hand,
    salt: u64,
) -> anyhow::Result<(String, f64)> {
    match hand.human {
        Some(seed) => {
            let mut rng = Rng::new(seed + salt, &site.start);
            drive::click_link_human(page, &site.link, &mut rng, &mut hand.at)
        }
        None => drive::click_link(page, &site.link),
    }
}

/// On a site's start page: click its link, go back, go forward. Returns the
/// address clicked, if the click was sent.
fn visit_site(
    page: &mut Page,
    site: &Site,
    hand: &mut Hand,
    navs: &mut Vec<Nav>,
    traces: Option<&Traces>,
) -> Option<String> {
    let host = site.host();
    let mut clicked = None;
    for source in Source::PAGE {
        let tracer = match (source, traces) {
            (Source::Link, Some(t)) => {
                crate::trace::Tracer::start(t.port, crate::trace::CLICK_CATEGORIES)
                    .inspect_err(|error| tracing::warn!(%error, "no trace"))
                    .ok()
            }
            _ => None,
        };
        let act = match source {
            Source::Link => click(page, site, hand, 0).map(|(href, t)| {
                clicked = Some(href);
                t
            }),
            Source::Back => drive::history(page, -1),
            Source::Forward => drive::history(page, 1),
            _ => continue,
        };
        let nav = act.and_then(|input| {
            let (shown, reading, offset) = drive::wait_shown(page, input)?;
            if let (Some(tracer), Some(t)) = (tracer, traces) {
                let file = t.dir.join(format!("{host}.json"));
                if let Err(error) = tracer.finish(&file) {
                    tracing::warn!(%error, "trace not written");
                }
            }
            if shown.is_none() {
                tracing::warn!(site = %host, ?source, state = %page.describe(), "never showed");
            }
            Ok(Nav {
                site: host.clone(),
                source,
                url: reading.url.clone(),
                ms: shown.map(|s| s.ms),
                served: shown.map(|s| match source {
                    Source::Back | Source::Forward => timing::history_served(s.served),
                    _ => s.served,
                }),
                visible: reading.vis == "visible",
                clock_offset_ms: offset,
                error: shown.is_none().then(|| "never showed".to_owned()),
                live_ms: None,
                sent: true,
                walk: None,
            })
        });
        match nav {
            Ok(nav) => {
                tracing::debug!(site = host, ?source, ms = ?nav.ms, served = ?nav.served, "navigation");
                let failed = nav.ms.is_none();
                navs.push(nav);
                drive::settle(page);
                if failed {
                    // Back and forward depend on the click, so a miss ends the site.
                    return clicked;
                }
            }
            Err(error) => {
                tracing::warn!(site = host, ?source, error = %format!("{error:#}"), "navigation failed");
                navs.push(Nav {
                    site: host.clone(),
                    source,
                    url: String::new(),
                    ms: None,
                    served: None,
                    visible: false,
                    clock_offset_ms: 0.0,
                    error: Some(format!("{error:#}")),
                    live_ms: None,
                    sent: false,
                    walk: None,
                });
                return clicked;
            }
        }
    }
    clicked
}

/// On the linked page after forward: read it, go back, and click the same link
/// again.
fn link_again(
    page: &mut Page,
    site: &Site,
    hand: &mut Hand,
    hands: &mut dyn Hands,
    navs: &mut Vec<Nav>,
) {
    let host = site.host();
    std::thread::sleep(READ);
    let back = drive::history(page, -1).and_then(|input| drive::wait_shown(page, input));
    if let Err(error) = back {
        tracing::warn!(site = host, error = %format!("{error:#}"), "going back to click again failed");
        return;
    }
    drive::settle(page);
    let nav = click(page, site, hand, 1_000).and_then(|(_, input)| {
        let (shown, reading, offset) = drive::wait_shown(page, input)?;
        // A seen frame counts from the chrome's frame that showed it, and the
        // live page's paint is kept beside it.
        let seen = hands.covered(input)?.map(|frame| frame - input);
        let live_ms = shown.map(|s| s.ms);
        Ok(Nav {
            site: host.clone(),
            source: Source::LinkAgain,
            url: reading.url.clone(),
            ms: seen.or(live_ms),
            served: match seen {
                Some(_) => Some(Served::SeenFrame),
                None => shown.map(|s| s.served),
            },
            visible: reading.vis == "visible",
            clock_offset_ms: offset,
            error: shown.is_none().then(|| "never showed".to_owned()),
            live_ms: seen.and(live_ms),
            sent: true,
            walk: None,
        })
    });
    match nav {
        Ok(nav) => {
            tracing::debug!(site = host, ms = ?nav.ms, served = ?nav.served, "link again");
            navs.push(nav);
            drive::settle(page);
        }
        Err(error) => {
            tracing::warn!(site = host, error = %format!("{error:#}"), "link again failed");
        }
    }
}

fn free_port() -> anyhow::Result<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").context("finding a free port")?;
    Ok(listener.local_addr()?.port())
}
