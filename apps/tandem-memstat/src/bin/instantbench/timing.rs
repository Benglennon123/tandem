//! From what the probe read in a page to a time on the benchmark's clock, and
//! how the page was served. Pure, so it is tested without a browser.

use serde::Deserialize;

use crate::record::Served;

/// What the probe reports, as `READ` returns it.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct Reading {
    /// The page's clock when read, in ms since the epoch.
    pub(crate) now: f64,
    /// Where the page is.
    pub(crate) url: String,
    /// `document.visibilityState`.
    pub(crate) vis: String,
    /// When the document first painted, on its clock.
    pub(crate) fcp: Option<f64>,
    /// Each first frame after a restore from the back/forward cache.
    #[serde(default)]
    pub(crate) shows: Vec<f64>,
    /// Each first frame after the page turned visible again.
    #[serde(default)]
    pub(crate) unhides: Vec<f64>,
    /// Each time the page turned visible again, from the buffered entries. A
    /// probe added after the change sees only these.
    #[serde(default)]
    pub(crate) marks: Vec<f64>,
    /// The document's navigation timing, read at its first paint.
    pub(crate) nav: Option<NavTiming>,
}

/// The parts of a navigation timing entry that say how it was served.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct NavTiming {
    /// When a page loaded ahead was shown, or 0.
    pub(crate) activation: f64,
    /// Bytes over the network, 0 from the HTTP cache.
    pub(crate) transfer: f64,
    /// The document's size.
    pub(crate) decoded: f64,
    /// Time looking the host up.
    pub(crate) dns: f64,
    /// Time opening the connection.
    pub(crate) connect: f64,
    /// `deliveryType`, such as `navigational-prefetch`.
    #[serde(default)]
    pub(crate) delivery: String,
}

/// The page's clock minus the benchmark's, in ms, from a reading of the page's
/// clock `page_now` taken between `sent` and `received` on the benchmark's.
pub(crate) fn offset(page_now: f64, sent: f64, received: f64) -> f64 {
    page_now - f64::midpoint(sent, received)
}

/// A page on screen: how long after the input, and how it was served.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Shown {
    /// From the input to the first frame, in ms.
    pub(crate) ms: f64,
    /// How it was served.
    pub(crate) served: Served,
}

/// The new page's first frame after `input`, both on the benchmark's clock, if
/// one has shown. The page's times convert with `offset`. A restore from the
/// back/forward cache shows the old document again, so its first frame after
/// the input counts. A new document counts from its first paint. A page that
/// painted before the input and was hidden counts from its first frame after
/// it turned visible again, or failing that from the moment it turned visible.
pub(crate) fn shown(reading: &Reading, offset: f64, input: f64) -> Option<Shown> {
    let local = |t: f64| t - offset;
    if let Some(&t) = reading.shows.iter().find(|&&t| local(t) >= input) {
        return Some(Shown {
            ms: local(t) - input,
            served: Served::BackForwardCache,
        });
    }
    let fcp = local(reading.fcp?);
    if fcp < input {
        let after = |times: &[f64]| times.iter().map(|&t| local(t)).find(|&t| t >= input);
        let t = after(&reading.unhides).or_else(|| after(&reading.marks))?;
        return Some(Shown {
            ms: t - input,
            served: Served::Live,
        });
    }
    Some(Shown {
        ms: fcp - input,
        served: reading.nav.as_ref().map_or(Served::Cold, served),
    })
}

/// How a back or forward step in one tab was served. A page that turned
/// visible again without painting anew was restored from the back/forward
/// cache, even when the probe read its unhide before its `pageshow` frame.
pub(crate) fn history_served(served: Served) -> Served {
    match served {
        Served::Live => Served::BackForwardCache,
        other => other,
    }
}

/// How a new document was served, from its navigation timing.
pub(crate) fn served(nav: &NavTiming) -> Served {
    if nav.activation > 0.0 {
        Served::Ahead
    } else if nav.delivery == "navigational-prefetch" {
        Served::Prefetch
    } else if nav.transfer == 0.0 && nav.decoded > 0.0 {
        Served::HttpCache
    } else if nav.dns == 0.0 && nav.connect == 0.0 {
        Served::Warm
    } else {
        Served::Cold
    }
}

/// Pages loaded ahead, and how many of them were opened, from the statuses of
/// Chromium's `Preload` reports: `Ready` once loaded, `Success` once used.
pub(crate) fn count_ahead(statuses: impl IntoIterator<Item = String>) -> (usize, usize) {
    statuses
        .into_iter()
        .fold((0, 0), |(loaded, opened), s| match s.as_str() {
            "Ready" => (loaded + 1, opened),
            "Success" => (loaded, opened + 1),
            _ => (loaded, opened),
        })
}

/// Prerenders started, from the statuses of Chromium's
/// `Preload.prerenderStatusUpdated` reports: `Running` once started. A
/// prerender cancelled before it ran never says it. Its `Success` goes to the
/// page it became, which the tab's session may not hear, so shown prerenders
/// are counted from the navigations instead.
pub(crate) fn count_prerenders(statuses: impl IntoIterator<Item = String>) -> usize {
    statuses.into_iter().filter(|s| s == "Running").count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nav(activation: f64, transfer: f64, connect: f64) -> NavTiming {
        NavTiming {
            activation,
            transfer,
            decoded: 1000.0,
            dns: 0.0,
            connect,
            delivery: String::new(),
        }
    }

    #[test]
    fn the_offset_is_from_the_middle_of_the_round_trip() {
        assert!((offset(1010.0, 1000.0, 1004.0) - 8.0).abs() < 1e-9);
        assert!((offset(998.0, 1000.0, 1000.0) + 2.0).abs() < 1e-9);
    }

    #[test]
    fn a_new_document_counts_from_its_first_paint_on_our_clock() {
        // The page's clock runs 5 ms ahead of ours.
        let reading = Reading {
            fcp: Some(1_105.0),
            nav: Some(nav(0.0, 900.0, 12.0)),
            ..Reading::default()
        };
        let shown = shown(&reading, 5.0, 1_060.0);
        assert_eq!(
            shown,
            Some(Shown {
                ms: 40.0,
                served: Served::Cold
            })
        );
    }

    #[test]
    fn a_paint_before_the_input_is_the_old_page() {
        let reading = Reading {
            fcp: Some(900.0),
            ..Reading::default()
        };
        assert_eq!(shown(&reading, 0.0, 1_000.0), None);
    }

    #[test]
    fn a_restore_counts_from_its_first_frame_after_the_input() {
        let reading = Reading {
            fcp: Some(500.0),
            shows: vec![800.0, 1_012.0],
            nav: Some(nav(0.0, 900.0, 12.0)),
            ..Reading::default()
        };
        let shown = shown(&reading, 0.0, 1_000.0);
        assert_eq!(
            shown,
            Some(Shown {
                ms: 12.0,
                served: Served::BackForwardCache
            })
        );
    }

    #[test]
    fn a_page_shown_again_counts_from_its_first_frame_once_visible() {
        let reading = Reading {
            fcp: Some(500.0),
            unhides: vec![700.0, 1_009.0],
            marks: vec![1_002.0],
            ..Reading::default()
        };
        let want = Some(Shown {
            ms: 9.0,
            served: Served::Live,
        });
        assert_eq!(shown(&reading, 0.0, 1_000.0), want);
        let late_probe = Reading {
            unhides: Vec::new(),
            ..reading
        };
        assert_eq!(shown(&late_probe, 0.0, 1_000.0).map(|s| s.ms), Some(2.0));
    }

    #[test]
    fn served_reads_the_navigation_timing() {
        assert_eq!(served(&nav(30.0, 900.0, 12.0)), Served::Ahead);
        assert_eq!(served(&nav(0.0, 0.0, 0.0)), Served::HttpCache);
        assert_eq!(served(&nav(0.0, 900.0, 0.0)), Served::Warm);
        assert_eq!(served(&nav(0.0, 900.0, 12.0)), Served::Cold);
    }

    #[test]
    fn pages_ahead_count_when_ready_and_open_when_used() {
        let statuses = ["Running", "Ready", "Success", "Running", "Ready", "Failure"];
        assert_eq!(count_ahead(statuses.map(str::to_owned)), (2, 1));
    }

    #[test]
    fn prerenders_count_when_running() {
        let statuses = [
            "Pending", "Running", "Ready", "Success", "Running", "Failure",
        ];
        assert_eq!(count_prerenders(statuses.map(str::to_owned)), 2);
    }

    #[test]
    fn a_history_step_shown_again_came_from_the_cache() {
        assert_eq!(history_served(Served::Live), Served::BackForwardCache);
        assert_eq!(history_served(Served::HttpCache), Served::HttpCache);
    }
}
