//! The tab phase: addresses typed in new tabs, then returning to tabs still
//! loaded and to tabs the browser unloaded, then the same addresses typed again
//! until tandem may load them ahead. Each is timed from its input to the frame
//! that shows the page, read by the probe, as the link phase is.
//!
//! 1. Each site opens in a new tab, typed: `typed`.
//! 2. Each tab but the front one comes to the front again: `tab return`.
//! 3. Each tab but the front one is unloaded, then returned to: `unloaded return`.
//!    With `--back-after-return`, each first follows its link while hidden, and
//!    the back button is pressed after the return: `back after return`. A tab
//!    that lost its history on unloading does not go back, and is not timed.
//! 4. The tabs close. Each address is typed twice more in a new tab that closes
//!    after it loads. The second visit is `typed revisit`. The third is `typed
//!    again`: tandem's command bar loads a page ahead once the human visited it
//!    twice.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use anyhow::bail;
use tandem_memstat::cdp::{self, Page, Target};

use crate::drive;
use crate::hands::{Hands, Opened};
use crate::record::{Nav, Served, Source};
use crate::sites::Site;

/// How long a new tab's page gets to appear in the list.
const APPEAR_WAIT: Duration = Duration::from_secs(10);
/// After unloading, before returning, so the renderer is gone.
const AFTER_UNLOAD: Duration = Duration::from_millis(300);

/// A tab the phase opened.
struct Tab {
    host: String,
    url: String,
    id: String,
    page: Page,
}

/// Runs the phase over `sites`, each a new tab, with `hands`.
pub(crate) fn run(
    hands: &mut dyn Hands,
    port: u16,
    sites: &[Site],
    back_after_return: bool,
    navs: &mut Vec<Nav>,
) -> anyhow::Result<()> {
    let mut tabs = Vec::new();
    for site in sites {
        let (opened, tab) = open_typed(hands, port, site)?;
        if let Some(mut tab) = tab {
            push(navs, hands, &mut tab, Source::Typed, opened);
            tabs.push(tab);
        }
    }
    let Some(last) = tabs.last() else {
        bail!("no tab opened");
    };
    let mut front = last.host.clone();
    for tab in &mut tabs {
        if tab.host == front {
            continue;
        }
        let input = hands.select(&tab.host, &tab.id)?;
        push(
            navs,
            hands,
            tab,
            Source::TabReturn,
            Opened {
                input,
                ..Opened::default()
            },
        );
        front.clone_from(&tab.host);
    }
    for tab in &mut tabs {
        if tab.host == front {
            continue;
        }
        if back_after_return {
            follow_link(tab, sites)?;
        }
        hands.unload(&tab.host, &tab.id)?;
        std::thread::sleep(AFTER_UNLOAD);
        let known = ids(port)?;
        // A tab that keeps its browser when it unloads keeps its page's ID.
        let kept = known.contains(&tab.id);
        let opened = hands.return_unloaded(&tab.host, &tab.url)?;
        let found = if kept {
            cdp::pages(port)?.into_iter().find(|t| t.id == tab.id)
        } else {
            find_new(port, &known, &tab.host)
        };
        let Some(target) = found else {
            tracing::warn!(site = tab.host, "the unloaded tab never came back");
            continue;
        };
        let mut page = Page::attach(port, &target)?;
        drive::prepare(&mut page)?;
        tab.page = page;
        tab.id = target.id;
        push(navs, hands, tab, Source::UnloadedReturn, opened);
        front.clone_from(&tab.host);
        if back_after_return {
            step_back(navs, hands, tab);
        }
    }
    for tab in tabs.iter().rev() {
        hands.select(&tab.host, &tab.id)?;
        hands.close(&tab.id)?;
    }
    drop(tabs);
    for pass in [Source::TypedRevisit, Source::TypedAgain] {
        for site in sites {
            let (opened, tab) = open_typed(hands, port, site)?;
            if let Some(mut tab) = tab {
                push(navs, hands, &mut tab, pass, opened);
                hands.close(&tab.id)?;
            }
        }
    }
    Ok(())
}

/// Opens the link `tab`'s site names in the tab, untimed, so it has a page to
/// go back to.
fn follow_link(tab: &mut Tab, sites: &[Site]) -> anyhow::Result<()> {
    let Some(site) = sites.iter().find(|s| s.host() == tab.host) else {
        return Ok(());
    };
    let selector = serde_json::to_string(&site.link)?;
    let href = tab
        .page
        .evaluate(&format!("document.querySelector({selector})?.href ?? ''"))?;
    let Some(href) = href.as_str().filter(|h| !h.is_empty()) else {
        tracing::warn!(site = tab.host, "no link to follow before unloading");
        return Ok(());
    };
    drive::open(&mut tab.page, href)?;
    drive::settle(&mut tab.page);
    Ok(())
}

/// Presses back in `tab`, just returned to, and records it as `back after
/// return` if a page showed. A tab that lost its history shows none.
fn step_back(navs: &mut Vec<Nav>, hands: &mut dyn Hands, tab: &mut Tab) {
    let shown = hands
        .history(&mut tab.page, false)
        .and_then(|opened| drive::wait_shown(&mut tab.page, opened.input));
    let (ms, url, offset, error) = match shown {
        Ok((Some(shown), reading, offset)) => (Some(shown.ms), reading.url, offset, None),
        Ok((None, reading, offset)) => (None, reading.url, offset, Some("no back".to_owned())),
        Err(error) => (None, String::new(), 0.0, Some(format!("{error:#}"))),
    };
    tracing::debug!(site = tab.host, ?ms, "back after return");
    navs.push(Nav {
        site: tab.host.clone(),
        source: Source::BackAfterReturn,
        url,
        ms,
        served: None,
        live_ms: None,
        visible: true,
        clock_offset_ms: offset,
        error,
        sent: true,
        walk: None,
    });
    drive::settle(&mut tab.page);
}

/// Types `site`'s address in a new tab and attaches to the page that opens.
fn open_typed(
    hands: &mut dyn Hands,
    port: u16,
    site: &Site,
) -> anyhow::Result<(Opened, Option<Tab>)> {
    let known = ids(port)?;
    let opened = hands.typed(&site.start)?;
    let host = site.host();
    let Some(target) = find_new(port, &known, &host) else {
        tracing::warn!(site = host, "the typed page never appeared");
        return Ok((opened, None));
    };
    let mut page = Page::attach(port, &target)?;
    drive::prepare(&mut page)?;
    Ok((
        opened,
        Some(Tab {
            host,
            url: site.start.clone(),
            id: target.id,
            page,
        }),
    ))
}

/// Waits for `tab` to show after `opened`, records it as `source`, and lets
/// the page settle. A typed page counts as shown first by its seen frame if
/// one covered it after the input: tandem covers a page opening in a new tab
/// from a page event, after the Return's reply, so it is asked for here.
fn push(
    navs: &mut Vec<Nav>,
    hands: &mut dyn Hands,
    tab: &mut Tab,
    source: Source,
    mut opened: Opened,
) {
    let nav = match drive::wait_shown(&mut tab.page, opened.input) {
        Ok((shown, reading, offset)) => {
            let typed = matches!(
                source,
                Source::Typed | Source::TypedRevisit | Source::TypedAgain
            );
            if typed
                && !opened.ahead
                && !opened.last_frame
                && let Ok(Some(frame)) = hands.covered(opened.input)
            {
                opened.frame = Some(frame);
                opened.last_frame = true;
            }
            // A page loaded ahead in tandem painted while hidden and may never
            // turn visible, so the chrome's frame that showed it counts. A tab
            // covered with its last frame, or a page with its seen frame, counts
            // from the frame that showed it, and the live page's paint is kept
            // beside it.
            let framed = opened.frame.map(|f| f - opened.input);
            let live_ms = shown.map(|s| s.ms);
            let ms = if opened.last_frame {
                framed
            } else {
                live_ms.or(framed)
            };
            Nav {
                site: tab.host.clone(),
                source,
                url: reading.url.clone(),
                ms,
                served: ms.map(|_| match shown {
                    _ if opened.last_frame && source == Source::UnloadedReturn => Served::LastFrame,
                    _ if opened.last_frame => Served::SeenFrame,
                    Some(s) if !opened.ahead => s.served,
                    _ => Served::Ahead,
                }),
                live_ms: if opened.last_frame { live_ms } else { None },
                visible: reading.vis == "visible",
                clock_offset_ms: offset,
                error: ms.is_none().then(|| {
                    let local = |t: f64| t - offset - opened.input;
                    format!(
                        "never showed: ahead {}, fcp {:?}, marks {:?}, unhides {:?}, vis {}",
                        opened.ahead,
                        reading.fcp.map(local),
                        reading.marks.iter().copied().map(local).collect::<Vec<_>>(),
                        reading
                            .unhides
                            .iter()
                            .copied()
                            .map(local)
                            .collect::<Vec<_>>(),
                        reading.vis
                    )
                }),
                sent: true,
                walk: None,
            }
        }
        Err(error) => Nav {
            site: tab.host.clone(),
            source,
            url: String::new(),
            ms: None,
            served: None,
            visible: false,
            clock_offset_ms: 0.0,
            error: Some(format!("{error:#}")),
            live_ms: None,
            sent: true,
            walk: None,
        },
    };
    tracing::debug!(site = tab.host, ?source, ms = ?nav.ms, served = ?nav.served, "navigation");
    if source == Source::UnloadedReturn {
        log_phases(&mut tab.page, &tab.host, opened.input, nav.clock_offset_ms);
    }
    navs.push(nav);
    drive::settle(&mut tab.page);
}

/// The IDs of every page the browser lists.
fn ids(port: u16) -> anyhow::Result<HashSet<String>> {
    Ok(cdp::pages(port)?.into_iter().map(|t| t.id).collect())
}

/// Waits for a page not in `known` whose address holds `host`.
fn find_new(port: u16, known: &HashSet<String>, host: &str) -> Option<Target> {
    let deadline = Instant::now() + APPEAR_WAIT;
    while Instant::now() < deadline {
        let found = cdp::pages(port).ok().and_then(|pages| {
            pages
                .into_iter()
                .find(|t| !known.contains(&t.id) && t.url.contains(host) && !t.socket.is_empty())
        });
        if found.is_some() {
            return found;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

/// Reads where an unloaded tab's reload spent its time, on the page's clock:
/// the document's start, its request, its first byte, its first paint and its
/// visibility changes, each in ms from the input. Logged for finding the wait, not recorded.
const PHASES: &str = "(() => { const n = performance.getEntriesByType('navigation')[0] || {};\
 const p = performance.getEntriesByName('first-contentful-paint')[0];\
 const v = performance.getEntriesByType('visibility-state').map(e => [e.name, e.startTime]);\
 return { origin: performance.timeOrigin, request: n.requestStart ?? null,\
 response: n.responseStart ?? null, fcp: p ? p.startTime : null, vis: v }; })()";

/// The page's visibility changes, as `visible@12 hidden@40`, in ms from the
/// input, given the page's `origin` there.
fn visibility(changes: &serde_json::Value, origin: f64) -> String {
    let Some(changes) = changes.as_array() else {
        return String::new();
    };
    changes
        .iter()
        .map(|c| {
            format!(
                "{}@{}",
                c[0].as_str().unwrap_or("?"),
                (origin + c[1].as_f64().unwrap_or(0.0)).round()
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Logs the phases of a page's load after `input`, with the page clock's `offset`.
fn log_phases(page: &mut Page, host: &str, input: f64, offset: f64) {
    let Ok(v) = page.evaluate(PHASES) else { return };
    let origin = v["origin"].as_f64().unwrap_or(0.0) - offset - input;
    let at = |k: &str| v[k].as_f64().map(|t| (origin + t).round());
    tracing::info!(
        site = host,
        start = origin.round(),
        request = ?at("request"),
        response = ?at("response"),
        fcp = ?at("fcp"),
        visibility = %visibility(&v["vis"], origin),
        "unloaded return phases, ms from the input"
    );
}
