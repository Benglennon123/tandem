//! The open benchmark, `--open`: how long web apps take to open, and where
//! that wait goes. Each page of `bench/open-sites.txt` gets three visits in
//! one tab, each timed from the input to its largest contentful paint and to
//! settled, the load ending or the last long task, whichever came last:
//!
//! - cold: the first visit, with nothing of the site in the profile;
//! - back: back to it from a blank page, as a live tab returns, which the
//!   back/forward cache serves when it can. The yardstick for keeping apps
//!   resident;
//! - return: typed again from a blank page, in a fresh renderer with only the
//!   disk caches warm. A typed navigation never comes from the back/forward
//!   cache.
//!
//! Before each site's cold visit the replay closes every connection, so it
//! opens its own. Its later visits keep them, as live sites do. With `--trace`, an extra pass traces
//! each cold and return visit and breaks its wait down, see `breakdown.rs`.
//! The sites are replayed with each response's recorded server time, see
//! `replay/`.

mod breakdown;
mod tally;
mod visit;

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tandem_memstat::cdp::Page;

pub(crate) use self::breakdown::Breakdown;
pub(crate) use self::tally::{Tally, render, tally};
use self::visit::{Expect, Reading, Times};
use crate::record::{Nav, Served, Source};
use crate::trace::Tracer;
use crate::{drive, replay, timing, walk};

/// The probe, run in every document before its own scripts.
const PROBE: &str = include_str!("probe.js");

/// The page between visits: blank, of no site.
pub(crate) const BETWEEN: &str = "about:blank";

/// Cookies that answer a consent page before the sites open, the same in
/// every browser and in the recording: YouTube's and Google's, declining
/// everything, as a fresh European profile is asked. Domain, name, value.
pub(crate) const CONSENT: [(&str, &str, &str); 2] = [
    (".youtube.com", "SOCS", "CAI"),
    (".google.com", "SOCS", "CAI"),
];

/// Between polls of the page.
const POLL: Duration = Duration::from_millis(100);

/// One of a page's three visits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    /// The first visit, nothing of the site in the profile.
    Cold,
    /// Back to the page in its live tab.
    Back,
    /// Typed again, in a fresh renderer, the disk caches warm.
    Return,
}

impl Kind {
    /// Every kind, in the order a page gets them.
    pub(crate) const ALL: [Kind; 3] = [Kind::Cold, Kind::Back, Kind::Return];

    /// The navigation source the summary counts it under.
    pub(crate) fn source(self) -> Source {
        match self {
            Kind::Cold => Source::OpenCold,
            Kind::Back => Source::OpenBack,
            Kind::Return => Source::OpenReturn,
        }
    }

    /// Its name in the table.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Kind::Cold => "cold",
            Kind::Back => "back",
            Kind::Return => "return",
        }
    }
}

/// One visit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Visit {
    /// The site, such as `github.com`.
    pub(crate) site: String,
    /// Which visit.
    pub(crate) kind: Kind,
    /// Its times.
    pub(crate) times: Times,
    /// Where the page ended up, a host, when a redirect took it elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) landed: Option<String>,
    /// For a back visit the back/forward cache did not serve, Chromium's
    /// reasons.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) not_cached: Vec<String>,
    /// The final document's navigation timing: its connection, server time
    /// and body, as the page saw them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) document: Option<visit::Nav>,
    /// Requests the replay answered, and of those the ones it lacked.
    pub(crate) requests: usize,
    pub(crate) missed: usize,
    /// For a traced return visit, whether its renderer was not the cold one's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fresh_renderer: Option<bool>,
    /// Where the wait went, for a traced visit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) breakdown: Option<Breakdown>,
    /// What went wrong, if the visit failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
}

/// What the open benchmark needs.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Plan<'a> {
    /// The pages, in order.
    pub(crate) pages: &'a [String],
    /// Trace each cold and return visit.
    pub(crate) trace: bool,
}

/// The pages in `text`: one address per line. Blank lines and lines starting
/// `#` are skipped.
pub(crate) fn parse(text: &str) -> anyhow::Result<Vec<String>> {
    let mut pages = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        anyhow::ensure!(
            line.starts_with("https://"),
            "line {}: {line} is not an https address",
            i + 1
        );
        pages.push(line.to_owned());
    }
    Ok(pages)
}

/// The pages in the file at `path`.
pub(crate) fn read(path: &Path) -> anyhow::Result<Vec<String>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    parse(&text)
}

/// An address's host, without `www.`.
pub(crate) fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#', ':']).next().unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

/// Sets `cookies` in the page's browser.
pub(crate) fn set_cookies(page: &mut Page, cookies: &[(&str, &str, &str)]) {
    for (domain, name, value) in cookies {
        let set = page.call(
            "Network.setCookie",
            json!({ "domain": domain, "name": name, "value": value, "path": "/", "secure": true }),
        );
        if let Err(error) = set {
            tracing::warn!(domain, error = %format!("{error:#}"), "consent cookie not set");
        }
    }
}

/// Visits every page in `page`'s tab, adding each visit to `visits` and to
/// `navs` for the summary. `port` is the browser's DevTools port, for traces.
pub(crate) fn run(
    page: &mut Page,
    port: u16,
    plan: &Plan<'_>,
    navs: &mut Vec<Nav>,
    visits: &mut Vec<Visit>,
) -> anyhow::Result<()> {
    page.call_on_every_page("Page.enable", json!({}))?;
    page.call_on_every_page(
        "Page.addScriptToEvaluateOnNewDocument",
        json!({ "source": PROBE }),
    )?;
    page.keep_events();
    set_cookies(page, &CONSENT);
    for url in plan.pages {
        let site = host(url);
        tracing::info!(site, "opening");
        let mut cold_renderer = None;
        for kind in Kind::ALL {
            let cold_failed = visits.last().is_some_and(|v| {
                v.site == site && v.kind == Kind::Cold && v.times.lcp_ms.is_none()
            });
            if kind == Kind::Back && cold_failed {
                // Back needs the cold visit's page.
                continue;
            }
            let mut visit = match blank(page) {
                Ok(()) => one(page, port, plan, url, &site, kind),
                Err(error) => Err(error),
            }
            .unwrap_or_else(|error| failed(&site, kind, &error));
            match kind {
                Kind::Cold => cold_renderer = visit.breakdown.as_ref().map(|b| b.renderer),
                Kind::Return => {
                    visit.fresh_renderer = cold_renderer
                        .zip(visit.breakdown.as_ref().map(|b| b.renderer))
                        .map(|(a, b)| a != b);
                    if visit.fresh_renderer == Some(false) {
                        tracing::warn!(site, "the return visit reused the cold visit's renderer");
                    }
                }
                Kind::Back => {}
            }
            tracing::debug!(site, kind = kind.label(), lcp = ?visit.times.lcp_ms,
                settled = ?visit.times.settled_ms, served = ?visit.times.served, "visit");
            navs.push(Nav {
                site: site.clone(),
                source: kind.source(),
                url: visit.landed.clone().unwrap_or_else(|| site.clone()),
                ms: visit.times.lcp_ms,
                served: visit.times.served,
                visible: visit.times.visible,
                clock_offset_ms: 0.0,
                error: visit.error.clone(),
                live_ms: None,
                sent: visit.error.is_none(),
                walk: None,
            });
            visits.push(visit);
        }
    }
    let _ = blank(page);
    Ok(())
}

/// A visit that failed before it was timed.
fn failed(site: &str, kind: Kind, error: &anyhow::Error) -> Visit {
    tracing::warn!(site, kind = kind.label(), error = %format!("{error:#}"), "visit failed");
    Visit {
        site: site.to_owned(),
        kind,
        times: Times::default(),
        landed: None,
        not_cached: Vec::new(),
        document: None,
        requests: 0,
        missed: 0,
        fresh_renderer: None,
        breakdown: None,
        error: Some(format!("{error:#}")),
    }
}

/// One visit of `url`, from the blank page.
fn one(
    page: &mut Page,
    port: u16,
    plan: &Plan<'_>,
    url: &str,
    site: &str,
    kind: Kind,
) -> anyhow::Result<Visit> {
    // A site's first visit opens its own connections. Later visits keep
    // them, as the live sites do and as a person returning soon finds them.
    if kind == Kind::Cold {
        replay::drop_connections();
    }
    replay::set_first_visit(kind == Kind::Cold);
    let _ = replay::take_requests();
    let _ = page.take_events();
    let tracer = match (plan.trace, kind) {
        (true, Kind::Cold | Kind::Return) => Tracer::start(port, breakdown::CATEGORIES)
            .inspect_err(|error| tracing::warn!(%error, "no trace"))
            .ok(),
        _ => None,
    };
    let (input, expect) = match kind {
        Kind::Back => (drive::history(page, -1)?, Expect::Restore),
        _ => (drive::open(page, url)?, Expect::Document),
    };
    let (times, reading) = wait(page, input, expect);
    let mut events = Vec::new();
    if let Some(tracer) = tracer {
        let kept = tracer.finish_with(|v| events.extend(breakdown::Event::from_trace(&v)));
        if let Err(error) = kept {
            tracing::warn!(%error, "trace not read");
        }
    }
    let breakdown = match (&reading.nav, reading.lcp.or(reading.fcp)) {
        (Some(nav), Some(lcp)) if !events.is_empty() => {
            breakdown::of(&events, nav, lcp - reading.origin)
        }
        _ => None,
    };
    let not_cached = if kind == Kind::Back && times.served != Some(Served::BackForwardCache) {
        walk::reasons(&page.take_events())
    } else {
        Vec::new()
    };
    let requests: Vec<replay::Request> = replay::take_requests()
        .into_iter()
        .filter(|r| r.page)
        .collect();
    let landed = host(&reading.url);
    Ok(Visit {
        site: site.to_owned(),
        kind,
        error: times.lcp_ms.is_none().then(|| "no paint".to_owned()),
        landed: (reading.url.starts_with("http") && landed != site).then_some(landed),
        not_cached,
        document: reading.nav.clone(),
        requests: requests.len(),
        missed: requests.iter().filter(|r| r.missed).count(),
        fresh_renderer: None,
        breakdown,
        times,
    })
}

/// Polls the probe until the visit is done. Returns its times and the last
/// reading.
fn wait(page: &mut Page, input: f64, expect: Expect) -> (Times, Reading) {
    let mut last = Reading::default();
    loop {
        let sent = drive::now_ms();
        // While the page commits, its context may be gone for a moment.
        let read = page
            .evaluate(visit::READ)
            .ok()
            .and_then(|v| serde_json::from_value::<Reading>(v).ok());
        let received = drive::now_ms();
        if let Some(reading) = read {
            let offset = timing::offset(reading.now, sent, received);
            if let Some(times) = visit::verdict(&reading, offset, input, received, expect) {
                return (times, reading);
            }
            last = reading;
        } else if received - input >= visit::CAP_MS {
            return (
                Times {
                    capped: true,
                    ..Times::default()
                },
                last,
            );
        }
        std::thread::sleep(POLL);
    }
}

/// Opens the blank page between visits and waits for it.
fn blank(page: &mut Page) -> anyhow::Result<()> {
    drive::open(page, BETWEEN)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let there = page
            .evaluate("location.href")
            .is_ok_and(|v| v.as_str() == Some(BETWEEN));
        if there {
            // Let the old page go into the back/forward cache, or away.
            std::thread::sleep(Duration::from_millis(300));
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    anyhow::bail!("the blank page never opened")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_give_https_pages() -> anyhow::Result<()> {
        let pages = parse("# c\n\nhttps://www.a.org/x\n")?;
        assert_eq!(pages, ["https://www.a.org/x"]);
        assert_eq!(host(&pages[0]), "a.org");
        assert!(parse("http://a.org/").is_err());
        Ok(())
    }

    #[test]
    fn the_kept_list_parses() -> anyhow::Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/open-sites.txt");
        assert!(read(&path)?.len() >= 15);
        Ok(())
    }
}
