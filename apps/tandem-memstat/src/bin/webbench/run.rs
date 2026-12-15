//! One run: one benchmark in one browser, launched on a fresh profile, driven over
//! DevTools, then quit.
//!
//! tandem and Chrome are driven the same way. Each opens the benchmark as its first
//! tab, the one a person would see, gets `--remote-debugging-port`, and the page is
//! started and read with the same scripts. tandem is not driven over MCP: an agent
//! tab draws off screen, and a script on a site waits for the human to allow it, so
//! the run would differ from Chrome's in ways a person never sees.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use serde::Serialize;
use serde_json::Value;
use tandem_memstat::browser::{Browser, Kind, Launch, OCCLUDED_SWITCH, Show, WINDOW};
use tandem_memstat::cdp::{self, Page};
use tandem_memstat::open::free_port;

use crate::suite::{self, Bench};

/// How long a page gets to load and be ready to start. JetStream fetches all its
/// files first.
const READY_WAIT: Duration = Duration::from_secs(180);
/// A pause between the page being ready and the start, the same in every browser, so
/// launch work has settled.
const SETTLE: Duration = Duration::from_secs(5);
/// How often a running benchmark is checked. One small script each time, in every
/// browser alike.
const POLL: Duration = Duration::from_secs(5);

/// One browser as the benchmark runs it.
#[derive(Debug, Clone)]
pub(crate) struct Contender {
    /// Its name in the results, such as `tandem` or `tandem-noblock`.
    pub(crate) name: String,
    /// The browser.
    pub(crate) browser: Browser,
    /// For tandem, whether ad and tracker blocking is on.
    pub(crate) blocking: bool,
}

/// How runs are launched.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Mode {
    /// Window in front for a real run, hidden for a check of the automation.
    pub(crate) show: Show,
    /// Shortened benchmarks, for a check.
    pub(crate) quick: bool,
}

/// What one run measured.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct RunResult {
    /// The contender's name.
    pub(crate) browser: String,
    /// The benchmark.
    pub(crate) bench: Bench,
    /// Which run, from 1.
    pub(crate) run: usize,
    /// The browser's product and version, as DevTools reports it.
    pub(crate) version: String,
    /// The score, higher is better. `None` when the run failed.
    pub(crate) score: Option<f64>,
    /// The page's own result, as it shows it, and its other numbers.
    pub(crate) page: Value,
    /// The window when the run started.
    pub(crate) window: Value,
    /// Whether every poll saw the page visible and focused. A run that was not is
    /// throttled and not valid.
    pub(crate) visible_throughout: bool,
    /// Seconds from start to score.
    pub(crate) seconds: f64,
    /// Why the run failed, if it did.
    pub(crate) error: Option<String>,
}

/// Runs `bench` once in `who`, launched as `mode` says.
pub(crate) fn run(who: &Contender, bench: Bench, run: usize, mode: Mode) -> RunResult {
    let mut result = RunResult {
        browser: who.name.clone(),
        bench,
        run,
        version: String::new(),
        score: None,
        page: Value::Null,
        window: Value::Null,
        visible_throughout: false,
        seconds: 0.0,
        error: None,
    };
    if let Err(error) = launch_and_measure(who, bench, mode, &mut result) {
        result.error = Some(format!("{error:#}"));
    }
    result
}

fn launch_and_measure(
    who: &Contender,
    bench: Bench,
    mode: Mode,
    out: &mut RunResult,
) -> anyhow::Result<()> {
    let dir = tempfile::Builder::new()
        .prefix("tandem-webbench")
        .tempdir()?;
    let port = free_port()?;
    let url = bench.url(mode.quick);
    let launch = launch_for(who, dir.path(), port, url, mode.show)?;
    let name = who.browser.process_name()?;
    let log = dir.path().join("browser.log");
    let pid = tandem_memstat::launch::start(&who.browser, &launch, &log)
        .with_context(|| format!("starting {}", who.name))?;
    tracing::info!(browser = %who.name, bench = bench.title(), run = out.run, pid, "started");
    let measured = measure(port, bench, mode, url, out);
    let tree: Vec<(i32, String)> = tandem_memory::measure(pid)
        .map(|t| {
            t.processes
                .iter()
                .map(|p| (p.pid, p.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    tandem_memstat::launch::quit(pid, &name, &tree);
    measured.map_err(|e| anyhow::anyhow!("{e:#}{}", tandem_memstat::launch::log_tail(&log)))
}

/// The same environment for every browser: a fresh profile in `dir`, the same
/// window size, DevTools on `port`, no extensions, and `url` as the first tab.
fn launch_for(
    who: &Contender,
    dir: &Path,
    port: u16,
    url: &str,
    show: Show,
) -> anyhow::Result<Launch> {
    let mut switches = vec![
        format!("--remote-debugging-port={port}"),
        // A notification or another window passing over would count the page as
        // covered and hide it. Every Chromium browser gets it, tandem included.
        OCCLUDED_SWITCH.to_owned(),
    ];
    if show == Show::Hidden {
        // A hidden check would stall without these: rAF and timers stop in a
        // hidden window. Both browsers get them, and the numbers do not count.
        switches.push("--disable-renderer-backgrounding".into());
        switches.push("--disable-background-timer-throttling".into());
    }
    let mut launch = Launch {
        show,
        ..Launch::default()
    };
    match who.browser.kind {
        Kind::Tandem => {
            let profile = dir.join("profile");
            std::fs::create_dir_all(&profile).context("creating the tandem profile")?;
            std::fs::write(profile.join("settings.json"), tandem_settings(who.blocking))
                .context("writing tandem settings")?;
            launch.env = vec![
                format!("TANDEM_PROFILE={}", profile.display()),
                format!("TANDEM_CEF_CACHE={}", dir.join("cef").display()),
                format!("TANDEM_SOCKET={}", dir.join("t.sock").display()),
                format!("TANDEM_BENCH_WINDOW={}x{}", WINDOW.0, WINDOW.1),
                // Nobody touches the Mac during a run, so tandem would act as if
                // the person had left. A person running a benchmark is there.
                "TANDEM_BENCH_FRONT_SECS=86400".into(),
                "TANDEM_TELEMETRY=off".into(),
                format!("TANDEM_CHROMIUM_SWITCHES={}", switches.join(" ")),
            ];
            if show != Show::Front {
                launch.env.push("TANDEM_LAUNCH_BACKGROUND=1".into());
            }
            launch.args = vec![url.to_owned()];
        }
        Kind::Chromium => {
            launch.args = vec![
                format!("--user-data-dir={}", dir.display()),
                "--no-first-run".into(),
                "--no-default-browser-check".into(),
                // tandem sets this too, so neither asks for the keychain.
                "--use-mock-keychain".into(),
                format!("--window-size={},{}", WINDOW.0, WINDOW.1),
            ];
            launch.args.extend(switches);
            launch.args.push(url.to_owned());
        }
        Kind::Gecko => bail!(
            "{} is not Chromium, so its scores are not comparable here",
            who.name
        ),
        Kind::Ardia => bail!("{} runs only in tandem-membench", who.name),
    }
    Ok(launch)
}

/// tandem's settings for a run: the welcome skipped, since it would cover the
/// page, and blocking as asked. Blocking is on as tandem ships.
fn tandem_settings(blocking: bool) -> String {
    format!(
        r#"{{"version":1,"welcome":{{"shown":true}},"blocking":{{"ads_and_trackers":{blocking}}}}}"#
    )
}

/// Waits for the page, starts the benchmark, polls until it ends and reads it.
fn measure(
    port: u16,
    bench: Bench,
    mode: Mode,
    url: &str,
    out: &mut RunResult,
) -> anyhow::Result<()> {
    let deadline = Instant::now() + READY_WAIT;
    let (mut page, version) = loop {
        if let Some(found) = attach(port, url)? {
            break found;
        }
        if Instant::now() >= deadline {
            bail!("{url} did not open");
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    out.version = version;
    wait_until(&mut page, bench.ready(), READY_WAIT, "the page to be ready")?;
    // A check's numbers don't count, so it skips the settling and polls more often.
    let (settle, poll) = if mode.quick {
        (Duration::from_secs(1), Duration::from_secs(1))
    } else {
        (SETTLE, POLL)
    };
    std::thread::sleep(settle);
    out.window = page.evaluate(suite::WINDOW)?;
    let mut visible = shown(&out.window);
    let started = Instant::now();
    page.evaluate(&bench.start(mode.quick))
        .context("starting the benchmark")?;
    loop {
        std::thread::sleep(poll);
        let window = page.evaluate(suite::WINDOW)?;
        visible &= shown(&window);
        if page.evaluate(bench.done())?.as_bool() == Some(true) {
            break;
        }
        let limit = bench.limit(mode.quick);
        if started.elapsed() > limit {
            let stuck = page
                .evaluate(suite::STUCK)
                .unwrap_or_else(|e| serde_json::json!(e.to_string()));
            bail!(
                "no score after {} minutes, stuck at {stuck}",
                limit.as_secs() / 60
            );
        }
    }
    out.seconds = started.elapsed().as_secs_f64();
    out.visible_throughout = visible;
    let read = page.evaluate(bench.read())?;
    out.score = read["score"].as_f64().filter(|s| s.is_finite() && *s > 0.0);
    if let Some(error) = read["error"].as_str() {
        out.error = Some(error.to_owned());
    }
    out.page = read;
    Ok(())
}

/// The benchmark's tab and the browser's version, once DevTools lists it.
fn attach(port: u16, url: &str) -> anyhow::Result<Option<(Page, String)>> {
    let Ok(pages) = cdp::pages(port) else {
        return Ok(None);
    };
    let Some(target) = pages.iter().find(|t| t.url.starts_with(url_base(url))) else {
        return Ok(None);
    };
    let page = Page::attach(port, target)?;
    Ok(Some((page, cdp::version(port)?)))
}

/// `url` without its query, as the page may rewrite it.
fn url_base(url: &str) -> &str {
    url.split_once('?').map_or(url, |(base, _)| base)
}

fn wait_until(page: &mut Page, check: &str, wait: Duration, what: &str) -> anyhow::Result<()> {
    let deadline = Instant::now() + wait;
    loop {
        // The page may still be loading, which a failed evaluate means.
        if page
            .evaluate(check)
            .is_ok_and(|v| v.as_bool() == Some(true))
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            bail!("gave up waiting for {what}");
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn shown(window: &Value) -> bool {
    window["visible"].as_bool() == Some(true) && window["focused"].as_bool() == Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contender(kind: Kind, blocking: bool) -> Contender {
        Contender {
            name: "x".into(),
            browser: Browser {
                name: "x".into(),
                kind,
                app: "/x.app".into(),
                version: "?".into(),
                switches: None,
                env: Vec::new(),
            },
            blocking,
        }
    }

    fn switches(launch: &Launch) -> Vec<String> {
        let from_env = launch
            .env
            .iter()
            .find_map(|v| v.strip_prefix("TANDEM_CHROMIUM_SWITCHES="))
            .map(|s| s.split(' ').map(str::to_owned).collect::<Vec<_>>());
        from_env.unwrap_or_else(|| {
            launch
                .args
                .iter()
                .filter(|a| a.starts_with("--") && !a.starts_with("--user-data-dir"))
                .filter(|a| !a.contains("first-run") && !a.contains("default-browser"))
                .filter(|a| !a.contains("keychain") && !a.starts_with("--window-size"))
                .cloned()
                .collect()
        })
    }

    #[test]
    fn both_browsers_get_the_same_chromium_switches() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        for show in [Show::Front, Show::Hidden] {
            let tandem = launch_for(&contender(Kind::Tandem, true), dir.path(), 9, "u", show)?;
            let chrome = launch_for(&contender(Kind::Chromium, false), dir.path(), 9, "u", show)?;
            assert_eq!(switches(&tandem), switches(&chrome), "{show:?}");
            assert_eq!(tandem.args, ["u"]);
            assert_eq!(chrome.args.last().map(String::as_str), Some("u"));
            assert!(
                chrome
                    .args
                    .contains(&format!("--window-size={},{}", WINDOW.0, WINDOW.1))
            );
            assert!(
                tandem
                    .env
                    .contains(&format!("TANDEM_BENCH_WINDOW={}x{}", WINDOW.0, WINDOW.1))
            );
        }
        Ok(())
    }

    #[test]
    fn only_a_hidden_check_turns_off_throttling() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let front = launch_for(
            &contender(Kind::Chromium, false),
            dir.path(),
            9,
            "u",
            Show::Front,
        )?;
        assert!(
            !front
                .args
                .iter()
                .any(|a| a.contains("renderer-backgrounding") || a.contains("timer-throttling"))
        );
        let tandem = launch_for(
            &contender(Kind::Tandem, true),
            dir.path(),
            9,
            "u",
            Show::Front,
        )?;
        assert!(
            !tandem
                .env
                .iter()
                .any(|v| v.starts_with("TANDEM_LAUNCH_BACKGROUND"))
        );
        let hidden = launch_for(
            &contender(Kind::Tandem, true),
            dir.path(),
            9,
            "u",
            Show::Hidden,
        )?;
        assert!(
            hidden
                .env
                .contains(&"TANDEM_LAUNCH_BACKGROUND=1".to_owned())
        );
        assert_eq!(hidden.show, Show::Hidden);
        Ok(())
    }

    #[test]
    fn tandem_blocking_is_set_both_ways() -> anyhow::Result<()> {
        for blocking in [true, false] {
            let dir = tempfile::tempdir()?;
            launch_for(
                &contender(Kind::Tandem, blocking),
                dir.path(),
                9,
                "u",
                Show::Front,
            )?;
            let text = std::fs::read_to_string(dir.path().join("profile/settings.json"))?;
            let settings: Value = serde_json::from_str(&text)?;
            assert_eq!(settings["blocking"]["ads_and_trackers"], blocking);
            assert_eq!(settings["welcome"]["shown"], true);
        }
        Ok(())
    }

    #[test]
    fn a_tab_is_found_by_its_url_without_the_query() {
        assert_eq!(
            url_base("https://browserbench.org/Speedometer3.1/?iterationCount=1"),
            "https://browserbench.org/Speedometer3.1/"
        );
        assert_eq!(url_base("https://a/"), "https://a/");
    }

    #[test]
    fn a_page_counts_as_shown_only_visible_and_focused() {
        assert!(shown(
            &serde_json::json!({ "visible": true, "focused": true })
        ));
        assert!(!shown(
            &serde_json::json!({ "visible": true, "focused": false })
        ));
        assert!(!shown(
            &serde_json::json!({ "visible": false, "focused": true })
        ));
    }
}
