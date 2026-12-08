//! The history walk: many pages in one tab, then back through all of them and
//! forward again, as a person retraces a trail. One step back or forward is
//! what the link phase times. This times deeper steps too, where a small
//! back/forward cache runs out, and asks Chromium why each step it did not
//! serve from the cache missed.
//!
//! 1. Each site's start page opens in the tab, typed, then its link is clicked.
//!    Neither is timed.
//! 2. Back, one step at a time, to the first page: `walk back`.
//! 3. Forward, one step at a time, to the last page: `walk forward`.
//!
//! Each step is timed from the input to the first frame of the page. tandem
//! steps through its chrome, as its back and forward buttons do, through the
//! instant driver. Chrome steps over DevTools, the closest it allows, as the link
//! phase's back and forward do in both. A step the cache did not serve keeps
//! Chromium's reasons, from `Page.backForwardCacheNotUsed`, the same event in
//! every Chromium browser.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;
use serde_json::Value;
use tandem_memstat::cdp::Page;

use crate::hands::Hands;
use crate::record::{Nav, Run, Served, Source, Walk};
use crate::sites::Site;
use crate::{drive, timing};

/// The DevTools event Chromium sends for a history step the back/forward cache
/// did not serve.
const NOT_USED: &str = "Page.backForwardCacheNotUsed";

/// Runs the walk over `sites` in `page`'s tab.
pub(crate) fn run(
    page: &mut Page,
    hands: &mut dyn Hands,
    sites: &[Site],
    navs: &mut Vec<Nav>,
) -> anyhow::Result<()> {
    let mut entries = 0usize;
    for site in sites {
        let input = drive::open(page, &site.start)?;
        let _ = drive::wait_shown(page, input)?;
        drive::settle(page);
        entries += 1;
        match drive::click_link(page, &site.link) {
            Ok((_, input)) => {
                let _ = drive::wait_shown(page, input)?;
                drive::settle(page);
                entries += 1;
            }
            Err(error) => {
                tracing::warn!(site = %site.host(), error = %format!("{error:#}"), "walk click failed");
            }
        }
    }
    // Events from loading the trail are not the walk's.
    let _ = page.take_events();
    let deepest = entries.saturating_sub(1);
    for depth in 1..=deepest {
        if !step(page, hands, Source::WalkBack, depth, navs) {
            return Ok(());
        }
    }
    for depth in (0..deepest).rev() {
        if !step(page, hands, Source::WalkForward, depth, navs) {
            return Ok(());
        }
    }
    Ok(())
}

/// One step to the page at `depth`. Returns whether the walk can go on.
fn step(
    page: &mut Page,
    hands: &mut dyn Hands,
    source: Source,
    depth: usize,
    navs: &mut Vec<Nav>,
) -> bool {
    let forward = source == Source::WalkForward;
    let opened = match hands.history(page, forward) {
        Ok(opened) => opened,
        Err(error) => {
            tracing::warn!(?source, depth, error = %format!("{error:#}"), "walk step failed");
            return false;
        }
    };
    let input = opened.input;
    let shown = drive::wait_shown(page, input);
    let (shown, reading, offset) = match shown {
        Ok(found) => found,
        Err(error) => {
            tracing::warn!(?source, depth, error = %format!("{error:#}"), "walk step failed");
            return false;
        }
    };
    drive::settle(page);
    let not_cached = reasons(&page.take_events());
    // A ghost puts the page on screen before it is live.
    let ghost = opened.frame.map(|frame| frame - input);
    let host = reading.url.split('/').nth(2).unwrap_or_default().to_owned();
    let live_ms = shown.map(|s| s.ms);
    tracing::debug!(site = host, ?source, depth, ms = ?live_ms, ?ghost, ?not_cached, "walk step");
    navs.push(Nav {
        site: host,
        source,
        url: reading.url.clone(),
        ms: ghost.or(live_ms),
        served: shown.map(|s| timing::history_served(s.served)),
        visible: reading.vis == "visible",
        clock_offset_ms: offset,
        error: shown.is_none().then(|| "never showed".to_owned()),
        live_ms: ghost.and(live_ms),
        sent: true,
        walk: Some(Walk {
            depth,
            not_cached,
            ghost: ghost.is_some(),
        }),
    });
    shown.is_some()
}

/// Chromium's reasons in `events` for not serving a history step from the
/// back/forward cache, as `type: reason`, in order, without repeats.
pub(crate) fn reasons(events: &[Value]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for event in events.iter().filter(|e| e["method"] == NOT_USED) {
        let explained = event["params"]["notRestoredExplanations"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for e in explained {
            let reason = format!(
                "{}: {}",
                e["type"].as_str().unwrap_or("?"),
                e["reason"].as_str().unwrap_or("?")
            );
            if !out.contains(&reason) {
                out.push(reason);
            }
        }
    }
    out
}

/// The walk's steps of one label's runs, counted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Tally {
    /// Steps, back and forward.
    pub(crate) steps: usize,
    /// Of those, served from the back/forward cache.
    pub(crate) cached: usize,
    /// Of those, covered with their ghost while they loaded.
    pub(crate) ghosts: usize,
    /// Back steps by depth: steps, and of those cached.
    pub(crate) back_by_depth: BTreeMap<usize, (usize, usize)>,
    /// Each reason a step missed the cache, with how many steps it held up.
    pub(crate) not_cached: BTreeMap<String, usize>,
}

/// Counts the walk's steps in `runs`. `None` if there were none.
pub(crate) fn tally<'a>(runs: impl IntoIterator<Item = &'a Run>) -> Option<Tally> {
    let mut t = Tally::default();
    for nav in runs.into_iter().flat_map(|r| &r.navs) {
        let Some(walk) = &nav.walk else { continue };
        let cached = nav.served == Some(Served::BackForwardCache);
        t.steps += 1;
        t.cached += usize::from(cached);
        t.ghosts += usize::from(walk.ghost);
        if nav.source == Source::WalkBack {
            let d = t.back_by_depth.entry(walk.depth).or_default();
            d.0 += 1;
            d.1 += usize::from(cached);
        }
        for reason in &walk.not_cached {
            *t.not_cached.entry(reason.clone()).or_default() += 1;
        }
    }
    (t.steps > 0).then_some(t)
}

/// The tally as text: the hit rate, back steps by depth, and the reasons.
pub(crate) fn render(label: &str, t: &Tally) -> String {
    let mut out = String::new();
    let pct = |a: usize, b: usize| {
        if b == 0 {
            0.0
        } else {
            100.0 * a as f64 / b as f64
        }
    };
    let _ = write!(
        out,
        "{label:<10} cached {}/{} ({:.0}%), ghosts {}; back by depth",
        t.cached,
        t.steps,
        pct(t.cached, t.steps),
        t.ghosts
    );
    for (depth, (n, cached)) in &t.back_by_depth {
        let _ = write!(out, " {depth}:{cached}/{n}");
    }
    out.push('\n');
    let mut reasons: Vec<(&String, &usize)> = t.not_cached.iter().collect();
    reasons.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for (reason, n) in reasons {
        let _ = writeln!(out, "{:<10}   {n:>3}  {reason}", "");
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reasons_come_from_the_not_used_event_only() {
        let events = [
            json!({ "method": "Preload.prefetchStatusUpdated", "params": { "status": "Ready" } }),
            json!({ "method": NOT_USED, "params": { "notRestoredExplanations": [
                { "type": "Circumstantial", "reason": "CacheLimit" },
                { "type": "PageSupportNeeded", "reason": "UnloadHandlerExistsInMainFrame" },
            ] } }),
            json!({ "method": NOT_USED, "params": { "notRestoredExplanations": [
                { "type": "Circumstantial", "reason": "CacheLimit" },
            ] } }),
        ];
        assert_eq!(
            reasons(&events),
            [
                "Circumstantial: CacheLimit",
                "PageSupportNeeded: UnloadHandlerExistsInMainFrame"
            ]
        );
        assert!(reasons(&events[..1]).is_empty());
    }
}
