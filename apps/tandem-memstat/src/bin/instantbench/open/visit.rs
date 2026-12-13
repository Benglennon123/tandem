//! From what the open probe read to one visit's times: when the page's
//! largest paint came, when it settled, and whether to keep waiting. Pure, so
//! it is tested without a browser.

use serde::{Deserialize, Serialize};

use crate::record::Served;
use crate::timing;

/// Reads the probe and the document's navigation timing, with the page's clock.
pub(crate) const READ: &str = "(() => { const o = globalThis.__open || {};\
 const n = performance.getEntriesByType('navigation')[0];\
 return { now: performance.timeOrigin + performance.now(), origin: performance.timeOrigin,\
 url: location.href, vis: document.visibilityState, ready: document.readyState,\
 lcp: o.lcp ?? null, fcp: o.fcp ?? null, long: o.long || [], shows: o.shows || [],\
 nav: n ? { fetch_start: n.fetchStart, dns_start: n.domainLookupStart, connect_end: n.connectEnd,\
 request_start: n.requestStart, response_start: n.responseStart, response_end: n.responseEnd,\
 load_end: n.loadEventEnd, transfer: n.transferSize, decoded: n.decodedBodySize,\
 dns: n.domainLookupEnd - n.domainLookupStart, connect: n.connectEnd - n.connectStart,\
 activation: n.activationStart || 0, delivery: n.deliveryType || '' } : null }; })()";

/// A settled page sits this long with no long task before its visit ends.
pub(crate) const QUIET_MS: f64 = 2000.0;
/// A page restored from the back/forward cache needs less.
pub(crate) const RESTORE_QUIET_MS: f64 = 1000.0;
/// A visit ends here, settled or not.
pub(crate) const CAP_MS: f64 = 20_000.0;

/// What the probe reports, as [`READ`] returns it. Times are on the page's
/// clock, in ms since the epoch, but the navigation timing's, which count
/// from the document's start.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct Reading {
    /// The page's clock when read.
    pub(crate) now: f64,
    /// When the document started.
    pub(crate) origin: f64,
    /// Where the page is.
    pub(crate) url: String,
    /// `document.visibilityState`.
    pub(crate) vis: String,
    /// `document.readyState`.
    pub(crate) ready: String,
    /// The latest largest contentful paint.
    pub(crate) lcp: Option<f64>,
    /// The first contentful paint.
    pub(crate) fcp: Option<f64>,
    /// Long tasks, start and end.
    #[serde(default)]
    pub(crate) long: Vec<(f64, f64)>,
    /// Each first frame after a restore from the back/forward cache.
    #[serde(default)]
    pub(crate) shows: Vec<f64>,
    /// The document's navigation timing.
    pub(crate) nav: Option<Nav>,
}

/// A document's navigation timing, in ms from its start.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Nav {
    /// The fetch starting, after redirects.
    pub(crate) fetch_start: f64,
    /// The host lookup starting.
    pub(crate) dns_start: f64,
    /// The connection opened.
    pub(crate) connect_end: f64,
    /// The request going out.
    pub(crate) request_start: f64,
    /// The first byte back.
    pub(crate) response_start: f64,
    /// The last byte back.
    pub(crate) response_end: f64,
    /// The load event ending, or 0 before.
    pub(crate) load_end: f64,
    /// Bytes over the network.
    pub(crate) transfer: f64,
    /// The document's size.
    pub(crate) decoded: f64,
    /// Time looking the host up.
    pub(crate) dns: f64,
    /// Time opening the connection.
    pub(crate) connect: f64,
    /// When a page loaded ahead was shown, or 0.
    pub(crate) activation: f64,
    /// `deliveryType`.
    #[serde(default)]
    pub(crate) delivery: String,
}

/// What to expect after the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Expect {
    /// A new document.
    Document,
    /// A page restored from the back/forward cache. A new document may load
    /// instead, when the cache could not keep it.
    Restore,
}

/// One visit's times, in ms from the input.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Times {
    /// To the largest contentful paint, or for a restore its first frame.
    pub(crate) lcp_ms: Option<f64>,
    /// To the first contentful paint, or for a restore its first frame.
    pub(crate) fcp_ms: Option<f64>,
    /// To the load ending or the last long task, whichever came last.
    pub(crate) settled_ms: Option<f64>,
    /// To the document starting. A few ms, more after a redirect in the page.
    pub(crate) start_ms: Option<f64>,
    /// How the page was served.
    pub(crate) served: Option<Served>,
    /// Long tasks to settled, and their time over 50 ms each.
    pub(crate) long_tasks: usize,
    pub(crate) blocking_ms: f64,
    /// The visit hit [`CAP_MS`] before it settled.
    pub(crate) capped: bool,
    /// The page was visible.
    pub(crate) visible: bool,
}

/// Whether the visit is done, from a reading taken at `now` on the
/// benchmark's clock, after an input at `input`. The page's times convert
/// with `offset`, the page's clock minus ours.
pub(crate) fn verdict(
    reading: &Reading,
    offset: f64,
    input: f64,
    now: f64,
    expect: Expect,
) -> Option<Times> {
    let local = |t: f64| t - offset;
    let capped = now - input >= CAP_MS;
    let longs_after = |from: f64| -> Vec<(f64, f64)> {
        reading
            .long
            .iter()
            .map(|&(a, b)| (local(a), local(b)))
            .filter(|&(a, _)| a >= from)
            .collect()
    };
    let new_document = reading.url.starts_with("http") && local(reading.origin) >= input - 20.0;
    if expect == Expect::Restore
        && !new_document
        && let Some(shown) = reading
            .shows
            .iter()
            .map(|&t| local(t))
            .find(|&t| t >= input)
    {
        let longs = longs_after(input);
        let last = longs.iter().map(|l| l.1).fold(shown, f64::max);
        if now - last < RESTORE_QUIET_MS && !capped {
            return None;
        }
        return Some(Times {
            lcp_ms: Some(shown - input),
            fcp_ms: Some(shown - input),
            settled_ms: Some(last - input),
            start_ms: None,
            served: Some(Served::BackForwardCache),
            long_tasks: longs.len(),
            blocking_ms: blocking(&longs),
            capped,
            visible: reading.vis == "visible",
        });
    }
    if !new_document {
        return capped.then(|| Times {
            capped,
            ..Times::default()
        });
    }
    let start = local(reading.origin);
    let nav = reading.nav.clone().unwrap_or_default();
    let loaded = reading.ready == "complete" && nav.load_end > 0.0;
    let longs = longs_after(start);
    let load_end = start + nav.load_end;
    let last_long = longs.iter().map(|l| l.1).fold(f64::MIN, f64::max);
    let lcp = reading.lcp.or(reading.fcp).map(local);
    let settled = load_end.max(last_long);
    let last = settled.max(lcp.unwrap_or(f64::MIN));
    if !capped && (!loaded || lcp.is_none() || now - last < QUIET_MS) {
        return None;
    }
    let to_settled: Vec<(f64, f64)> = longs.into_iter().filter(|l| l.1 <= settled).collect();
    Some(Times {
        lcp_ms: lcp.map(|t| t - input),
        fcp_ms: reading.fcp.map(|t| local(t) - input),
        settled_ms: loaded.then_some(settled - input),
        start_ms: Some(start - input),
        served: Some(timing::served(&timing::NavTiming {
            activation: nav.activation,
            transfer: nav.transfer,
            decoded: nav.decoded,
            dns: nav.dns,
            connect: nav.connect,
            delivery: nav.delivery.clone(),
        })),
        long_tasks: to_settled.len(),
        blocking_ms: blocking(&to_settled),
        capped,
        visible: reading.vis == "visible",
    })
}

/// The long tasks' time over 50 ms each.
fn blocking(longs: &[(f64, f64)]) -> f64 {
    longs
        .iter()
        .fold(0.0, |sum, (a, b)| sum + (b - a - 50.0).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(origin: f64) -> Reading {
        Reading {
            now: 0.0,
            origin,
            url: "https://a.org/".into(),
            vis: "visible".into(),
            ready: "complete".into(),
            lcp: Some(origin + 900.0),
            fcp: Some(origin + 400.0),
            long: vec![
                (origin + 500.0, origin + 620.0),
                (origin + 1500.0, origin + 1560.0),
            ],
            shows: Vec::new(),
            nav: Some(Nav {
                load_end: 1200.0,
                transfer: 30_000.0,
                decoded: 90_000.0,
                ..Nav::default()
            }),
        }
    }

    #[test]
    fn a_new_document_waits_for_quiet_then_counts_from_the_input() {
        // Page clock 7 ms ahead of ours; input at 1000, the document at 1010.
        let r = page(1017.0);
        let at = |now| verdict(&r, 7.0, 1000.0, now, Expect::Document);
        // The last long task ends at 2570 on our clock: not quiet yet.
        assert!(at(4000.0).is_none());
        let t = at(4600.0).unwrap_or_default();
        assert_eq!(t.lcp_ms, Some(910.0));
        assert_eq!(t.fcp_ms, Some(410.0));
        assert_eq!(t.start_ms, Some(10.0));
        assert_eq!(t.settled_ms, Some(1570.0));
        assert_eq!((t.long_tasks, t.blocking_ms), (2, 80.0));
        assert_eq!(t.served, Some(Served::Warm));
        assert!(!t.capped && t.visible);
    }

    #[test]
    fn the_old_page_or_a_page_still_loading_is_waited_on() {
        let old = page(500.0);
        assert!(verdict(&old, 0.0, 1000.0, 9000.0, Expect::Document).is_none());
        let mut loading = page(1010.0);
        loading.ready = "interactive".into();
        assert!(verdict(&loading, 0.0, 1000.0, 9000.0, Expect::Document).is_none());
        let capped = verdict(&loading, 0.0, 1000.0, 21_000.0, Expect::Document);
        let capped = capped.unwrap_or_default();
        assert!(capped.capped);
        assert_eq!(capped.settled_ms, None);
        assert_eq!(capped.lcp_ms, Some(910.0));
    }

    #[test]
    fn a_restore_counts_from_its_first_frame() {
        let mut r = page(500.0);
        r.shows = vec![900.0, 1040.0];
        r.long = vec![(600.0, 700.0), (1100.0, 1300.0)];
        assert!(verdict(&r, 0.0, 1000.0, 2000.0, Expect::Restore).is_none());
        let t = verdict(&r, 0.0, 1000.0, 2400.0, Expect::Restore).unwrap_or_default();
        assert_eq!(t.lcp_ms, Some(40.0));
        assert_eq!(t.settled_ms, Some(300.0));
        assert_eq!(t.served, Some(Served::BackForwardCache));
        assert_eq!((t.long_tasks, t.blocking_ms), (1, 150.0));
    }

    #[test]
    fn a_restore_the_cache_missed_loads_as_a_new_document() {
        let mut r = page(1010.0);
        r.nav = Some(Nav {
            load_end: 600.0,
            transfer: 0.0,
            decoded: 9.0,
            ..Nav::default()
        });
        r.long.clear();
        let t = verdict(&r, 0.0, 1000.0, 5000.0, Expect::Restore).unwrap_or_default();
        assert_eq!(t.served, Some(Served::HttpCache));
        assert_eq!(t.lcp_ms, Some(910.0));
    }
}
