//! The app phase: clicks that stay in their document, as on YouTube and GitHub.
//!
//! These sites catch a link click and draw the next page themselves, so no new
//! document paints and the link phase cannot time them. Here each site opens
//! once, untimed, then each of its links is clicked in turn, as a person
//! clicks, in the same document. The probe notes, on the page's clock:
//!
//! - `push`: when the address changed.
//! - `first`: the first frame after the click that added or removed nodes.
//!   What a person first sees move.
//! - `settled`: the last such frame before the page held still for
//!   [`QUIET_MS`]. The new page is drawn. This is the headline number.
//! - `click`: the click's own Event Timing duration, from the input to the
//!   next frame. Chromium only reports one of 16 ms or more, so none means
//!   under 16 ms.
//! - `blocking`: the main thread's long animation frames' blocking time
//!   between the click and `settled`.
//!
//! Chromium's reports of pages loaded ahead are counted per click too, since a
//! page loaded ahead for a click the site routes itself is never used.
//! A consent cookie, the same in every browser, keeps YouTube's consent page
//! away. Sites are in `bench/instant-app-sites.txt`. They need `--live`: a recording
//! cannot answer an app's API calls.

use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use serde::{Deserialize, Serialize};
use tandem_memstat::cdp::Page;

use crate::{drive, timing};

/// How long the page must hold still to count as drawn, in ms.
pub(crate) const QUIET_MS: f64 = 600.0;
/// How long a click gets to settle.
const CLICK_WAIT: Duration = Duration::from_secs(8);
/// How long an app gets to boot after its start page painted.
const BOOT_WAIT: Duration = Duration::from_millis(2500);
/// How long a link gets to appear.
const LINK_WAIT: Duration = Duration::from_secs(4);
/// Between polls.
const POLL: Duration = Duration::from_millis(50);
/// Cookies that answer a consent page before the sites open, the same in
/// every browser: YouTube's, declining everything, as a fresh European
/// profile is asked. Domain, name, value.
const CONSENT: [(&str, &str, &str); 1] = [(".youtube.com", "SOCS", "CAI")];

/// Reads the probe's app notes, with the page's clock.
const READ: &str = "(() => { const a = (globalThis.__instant || {}).app || {}; return {\
 now: performance.timeOrigin + performance.now(), url: location.href,\
 pushes: a.pushes || [], frames: a.frames || [], events: a.events || [], loafs: a.loafs || [] }; })()";

/// One site: a start page, then the links to click in turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AppSite {
    /// The page the visit starts on.
    pub(crate) start: String,
    /// CSS selectors, one per click, in order.
    pub(crate) clicks: Vec<String>,
}

impl AppSite {
    /// Its host, without `www.`.
    pub(crate) fn host(&self) -> String {
        let rest = self
            .start
            .split_once("://")
            .map_or(&*self.start, |(_, r)| r);
        let host = rest.split(['/', '?', '#', ':']).next().unwrap_or_default();
        host.strip_prefix("www.").unwrap_or(host).to_owned()
    }
}

/// The sites in `text`: one per line, the start page, then selectors split by
/// ` | `. Blank lines and lines starting `#` are skipped.
pub(crate) fn parse(text: &str) -> anyhow::Result<Vec<AppSite>> {
    let mut sites = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((start, rest)) = line.split_once(char::is_whitespace) else {
            bail!("line {}: no links after the page", i + 1);
        };
        if !start.starts_with("http") {
            bail!("line {}: {start} is not a web address", i + 1);
        }
        let clicks: Vec<String> = rest
            .split(" | ")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        if clicks.is_empty() {
            bail!("line {}: no links after the page", i + 1);
        }
        sites.push(AppSite {
            start: start.to_owned(),
            clicks,
        });
    }
    Ok(sites)
}

/// The sites in the file at `path`.
pub(crate) fn read(path: &Path) -> anyhow::Result<Vec<AppSite>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    parse(&text)
}

/// One click in the app phase.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct AppNav {
    /// The site, such as `github.com`.
    pub(crate) site: String,
    /// Which click on the site, from 0.
    pub(crate) step: usize,
    /// The selector clicked.
    pub(crate) selector: String,
    /// The link's address.
    pub(crate) href: String,
    /// The address once settled.
    pub(crate) url: String,
    /// The times, from the input, in ms. See the module doc.
    pub(crate) times: Times,
    /// Whether a new document loaded instead: then this click was not routed
    /// by the page.
    pub(crate) new_document: bool,
    /// Pages Chromium loaded ahead since the last click, and of those opened.
    pub(crate) ahead_loaded: usize,
    /// Prerenders Chromium started since the last click.
    pub(crate) prerenders: usize,
    /// What went wrong, if anything.
    pub(crate) error: Option<String>,
}

/// A click's times from the input, in ms.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Times {
    /// The address changed.
    pub(crate) push: Option<f64>,
    /// The first frame that changed the page.
    pub(crate) first: Option<f64>,
    /// The page drawn and still.
    pub(crate) settled: Option<f64>,
    /// The click's event duration, `None` under 16 ms.
    pub(crate) click: Option<f64>,
    /// Long animation frames' blocking time until settled.
    pub(crate) blocking: f64,
}

/// What the probe noted, on the page's clock.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct AppReading {
    /// The page's clock when read.
    pub(crate) now: f64,
    /// The address.
    pub(crate) url: String,
    /// Address changes.
    pub(crate) pushes: Vec<f64>,
    /// Frames that drew new or removed nodes.
    pub(crate) frames: Vec<f64>,
    /// Event timings.
    pub(crate) events: Vec<EventTime>,
    /// Long animation frames.
    pub(crate) loafs: Vec<Loaf>,
}

/// One Event Timing entry.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct EventTime {
    /// `click`, `pointerdown` or `pointerup`.
    pub(crate) name: String,
    /// When the input happened.
    pub(crate) start: f64,
    /// Input to the next frame.
    pub(crate) dur: f64,
}

/// One long animation frame.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct Loaf {
    /// When it began.
    pub(crate) start: f64,
    /// Its blocking time.
    pub(crate) blocking: f64,
}

/// The times of a click at `input`, on the benchmark's clock, from a reading
/// whose clock is `offset` ahead of it. Also whether the page has settled:
/// still for [`QUIET_MS`] after the last change, with the address changed.
pub(crate) fn measure(reading: &AppReading, offset: f64, input: f64) -> (Times, bool) {
    let local = |t: f64| t - offset;
    let after = |ts: &[f64]| -> Vec<f64> {
        let mut v: Vec<f64> = ts
            .iter()
            .map(|&t| local(t))
            .filter(|&t| t >= input)
            .collect();
        v.sort_by(f64::total_cmp);
        v
    };
    let pushes = after(&reading.pushes);
    let frames = after(&reading.frames);
    let now = local(reading.now);
    let push = pushes.first().map(|t| t - input);
    let first = frames.first().map(|t| t - input);
    // The first quiet gap after the address changed, or after the first change.
    let from = pushes.first().copied().unwrap_or(input);
    let mut settled = None;
    let mut still = false;
    let mut last = None;
    for (i, &t) in frames.iter().enumerate() {
        last = Some(t);
        let next = frames.get(i + 1).copied().unwrap_or(now);
        if t >= from && next - t >= QUIET_MS {
            settled = Some(t - input);
            still = true;
            break;
        }
    }
    // An address change with nothing drawn after it: drawn before it.
    if settled.is_none() && push.is_some() && now - from >= QUIET_MS {
        settled = last.map(|t| t - input).or(push);
        still = true;
    }
    let click = reading
        .events
        .iter()
        .filter(|e| (local(e.start) - input).abs() <= 150.0)
        .max_by_key(|e| match e.name.as_str() {
            "click" => 2,
            "pointerup" => 1,
            _ => 0,
        })
        .map(|e| e.dur);
    let end = settled.map_or(now, |s| input + s);
    let blocking = reading
        .loafs
        .iter()
        .filter(|l| {
            let t = local(l.start);
            t >= input - 50.0 && t <= end
        })
        .map(|l| l.blocking)
        .sum();
    (
        Times {
            push,
            first,
            settled,
            click,
            blocking,
        },
        still && push.is_some(),
    )
}

fn read_page(page: &mut Page) -> anyhow::Result<(AppReading, f64)> {
    let sent = drive::now_ms();
    let value = page.evaluate(READ)?;
    let received = drive::now_ms();
    let reading: AppReading = serde_json::from_value(value).context("reading the probe")?;
    let offset = timing::offset(reading.now, sent, received);
    Ok((reading, offset))
}

/// The document's identity: its time origin. A new document has a new one.
fn origin(page: &mut Page) -> f64 {
    page.evaluate("performance.timeOrigin")
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or_default()
}

/// Runs the app phase over `sites` in `page`'s tab.
pub(crate) fn run(page: &mut Page, sites: &[AppSite], navs: &mut Vec<AppNav>) {
    for (domain, name, value) in CONSENT {
        let set = page.call(
            "Network.setCookie",
            serde_json::json!({ "domain": domain, "name": name, "value": value, "path": "/", "secure": true }),
        );
        if let Err(error) = set {
            tracing::warn!(domain, error = %format!("{error:#}"), "consent cookie not set");
        }
    }
    for site in sites {
        let opened = drive::open(page, &site.start)
            .and_then(|input| drive::wait_shown(page, input).map(|_| ()));
        if let Err(error) = opened {
            tracing::warn!(site = %site.host(), error = %format!("{error:#}"), "app start failed");
            continue;
        }
        drive::settle(page);
        std::thread::sleep(BOOT_WAIT);
        let _ = drive::ahead_since(page);
        for (step, selector) in site.clicks.iter().enumerate() {
            let nav = click(page, site, step, selector);
            tracing::info!(
                site = %nav.site,
                step,
                settled = ?nav.times.settled.map(|t| t.round()),
                push = ?nav.times.push.map(|t| t.round()),
                first = ?nav.times.first.map(|t| t.round()),
                click = ?nav.times.click,
                blocking = nav.times.blocking.round(),
                prerenders = nav.prerenders,
                new_document = nav.new_document,
                error = nav.error.as_deref().unwrap_or(""),
                "app click"
            );
            let failed = nav.error.is_some();
            navs.push(nav);
            if failed {
                break;
            }
        }
    }
}

/// Clicks `selector` and waits for the page to settle.
fn click(page: &mut Page, site: &AppSite, step: usize, selector: &str) -> AppNav {
    let mut nav = AppNav {
        site: site.host(),
        step,
        selector: selector.to_owned(),
        ..AppNav::default()
    };
    let before = origin(page);
    // An app may still be drawing its links: look again for a while.
    let looking = Instant::now() + LINK_WAIT;
    let (href, input) = loop {
        match drive::click_link(page, selector) {
            Ok(found) => break found,
            Err(_) if Instant::now() < looking => std::thread::sleep(Duration::from_millis(250)),
            Err(error) => {
                nav.error = Some(format!("{error:#}"));
                return nav;
            }
        }
    };
    nav.href = href;
    let deadline = Instant::now() + CLICK_WAIT;
    loop {
        if let Ok((reading, offset)) = read_page(page) {
            let (times, done) = measure(&reading, offset, input);
            nav.times = times;
            nav.url = reading.url;
            if done {
                break;
            }
        }
        if origin(page) != before {
            nav.new_document = true;
            nav.error = Some("loaded a new document".into());
            break;
        }
        if Instant::now() >= deadline {
            nav.error = Some(if nav.times.push.is_none() {
                "the address never changed".into()
            } else {
                "never settled".into()
            });
            break;
        }
        std::thread::sleep(POLL);
    }
    let ahead = drive::ahead_since(page);
    nav.ahead_loaded = ahead.loaded;
    nav.prerenders = ahead.prerenders;
    // A person looks at the new page before the next click.
    std::thread::sleep(Duration::from_millis(400));
    nav
}

/// The phase's clicks of one label, summed up.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub(crate) struct Tally {
    /// Clicks timed.
    pub(crate) clicks: usize,
    /// Clicks that never settled or failed.
    pub(crate) failed: usize,
    /// Median and 95th percentile of settled, push and first.
    pub(crate) settled: (f64, f64),
    pub(crate) push: (f64, f64),
    pub(crate) first: (f64, f64),
    /// Share of clicks whose own response took 16 ms or more, and its median.
    pub(crate) slow_click_share: f64,
    pub(crate) click_p50: f64,
    /// Mean blocking time per click.
    pub(crate) blocking_mean: f64,
    /// Prerenders and pages loaded ahead, every click.
    pub(crate) prerenders: usize,
    pub(crate) ahead_loaded: usize,
    /// Settled median per site.
    pub(crate) by_site: Vec<(String, usize, f64)>,
}

fn pct(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let i = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[i.min(sorted.len() - 1)]
}

fn spread(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(f64::total_cmp);
    (pct(&v, 0.5), pct(&v, 0.95))
}

/// Sums up `navs`. `None` if there were none.
pub(crate) fn tally<'a>(navs: impl IntoIterator<Item = &'a AppNav>) -> Option<Tally> {
    let navs: Vec<&AppNav> = navs.into_iter().collect();
    if navs.is_empty() {
        return None;
    }
    let ok: Vec<&&AppNav> = navs
        .iter()
        .filter(|n| n.error.is_none() && n.times.settled.is_some())
        .collect();
    let pick = |f: fn(&Times) -> Option<f64>| ok.iter().filter_map(|n| f(&n.times)).collect();
    let clicks: Vec<f64> = ok.iter().filter_map(|n| n.times.click).collect();
    let mut sites: Vec<String> = Vec::new();
    for n in &ok {
        if !sites.contains(&n.site) {
            sites.push(n.site.clone());
        }
    }
    let by_site = sites
        .into_iter()
        .map(|s| {
            let v: Vec<f64> = ok
                .iter()
                .filter(|n| n.site == s)
                .filter_map(|n| n.times.settled)
                .collect();
            let n = v.len();
            (s, n, spread(v).0)
        })
        .collect();
    Some(Tally {
        clicks: ok.len(),
        failed: navs.len() - ok.len(),
        settled: spread(pick(|t| t.settled)),
        push: spread(pick(|t| t.push)),
        first: spread(pick(|t| t.first)),
        slow_click_share: if ok.is_empty() {
            0.0
        } else {
            clicks.len() as f64 / ok.len() as f64
        },
        click_p50: spread(clicks).0,
        blocking_mean: if ok.is_empty() {
            0.0
        } else {
            ok.iter().map(|n| n.times.blocking).sum::<f64>() / ok.len() as f64
        },
        prerenders: navs.iter().map(|n| n.prerenders).sum(),
        ahead_loaded: navs.iter().map(|n| n.ahead_loaded).sum(),
        by_site,
    })
}

/// The tally as text.
pub(crate) fn render(label: &str, t: &Tally) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{label:<10} settled p50 {:.0} p95 {:.0} | address p50 {:.0} | first change p50 {:.0} | \
         click over 16 ms {:.0}% (p50 {:.0}) | blocking {:.0} ms/click | prerenders {} | \
         clicks {} failed {}",
        t.settled.0,
        t.settled.1,
        t.push.0,
        t.first.0,
        100.0 * t.slow_click_share,
        t.click_p50,
        t.blocking_mean,
        t.prerenders,
        t.clicks,
        t.failed,
    );
    for (site, n, p50) in &t.by_site {
        let _ = writeln!(out, "{:<10}   {site:<20} settled p50 {p50:>5.0}  ({n})", "");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(now: f64, pushes: &[f64], frames: &[f64]) -> AppReading {
        AppReading {
            now,
            url: String::new(),
            pushes: pushes.to_vec(),
            frames: frames.to_vec(),
            events: vec![EventTime {
                name: "click".into(),
                start: 1000.0,
                dur: 48.0,
            }],
            loafs: vec![
                Loaf {
                    start: 500.0,
                    blocking: 30.0,
                },
                Loaf {
                    start: 1100.0,
                    blocking: 70.0,
                },
            ],
        }
    }

    #[test]
    fn settles_at_the_first_quiet_gap_after_the_address_changed() {
        // Clock offset 0. Input at 1000. A spinner frame, the push, content,
        // then quiet.
        let r = reading(2500.0, &[1150.0], &[600.0, 1020.0, 1200.0, 1300.0]);
        let (t, done) = measure(&r, 0.0, 1000.0);
        assert!(done);
        assert_eq!(t.push, Some(150.0));
        assert_eq!(t.first, Some(20.0));
        assert_eq!(t.settled, Some(300.0));
        assert_eq!(t.click, Some(48.0));
        assert_eq!(t.blocking, 70.0);
    }

    #[test]
    fn not_settled_while_frames_keep_coming_or_before_the_address_changes() {
        let r = reading(1500.0, &[1150.0], &[1200.0, 1300.0]);
        assert!(!measure(&r, 0.0, 1000.0).1);
        let r = reading(3000.0, &[], &[1200.0]);
        assert!(!measure(&r, 0.0, 1000.0).1);
    }

    #[test]
    fn the_page_clock_converts() {
        let r = reading(2500.0 + 40.0, &[1190.0], &[1340.0]);
        let (t, _) = measure(&r, 40.0, 1000.0);
        assert_eq!(t.push, Some(150.0));
        assert_eq!(t.settled, Some(300.0));
    }

    #[test]
    fn lines_give_a_page_and_its_clicks() -> anyhow::Result<()> {
        let sites = parse("# c\nhttps://github.com/a/b  #issues-tab | #code-tab\n")?;
        assert_eq!(sites[0].clicks, ["#issues-tab", "#code-tab"]);
        assert_eq!(sites[0].host(), "github.com");
        assert!(parse("https://a.org/").is_err());
        Ok(())
    }

    #[test]
    fn the_kept_list_parses() -> anyhow::Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/instant-app-sites.txt");
        assert!(!read(&path)?.is_empty());
        Ok(())
    }

    #[test]
    fn the_tally_counts_failures_apart() {
        let ok = AppNav {
            site: "github.com".into(),
            times: Times {
                settled: Some(200.0),
                push: Some(100.0),
                first: Some(30.0),
                click: None,
                blocking: 10.0,
            },
            prerenders: 1,
            ..AppNav::default()
        };
        let bad = AppNav {
            error: Some("never settled".into()),
            ..ok.clone()
        };
        let t = tally([&ok, &bad]).unwrap();
        assert_eq!((t.clicks, t.failed, t.prerenders), (1, 1, 2));
        assert_eq!(t.settled.0, 200.0);
        assert_eq!(t.slow_click_share, 0.0);
    }
}
