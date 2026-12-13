//! Where a page load's time went: one report per document from the page's own
//! Navigation Timing and paint timing, summed by site.
//!
//! The phases split the wait the human sees. `start` is the browser before it
//! fetched, the old page unloading and redirects included. `dns`, `connect`,
//! `server` and `download` are the network. `render` runs from the first byte of
//! the response to the first paint: parsing, scripts, style and layout. Then the
//! first paint, the largest paint, and the load event, each from the start. A
//! prerendered page counts its paints from when it was shown, since the human
//! did not wait for the part before.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::histogram::Histogram;

/// How a document came to load, as Navigation Timing names it.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum LoadKind {
    /// A link, a typed address or a script.
    #[default]
    Navigate,
    /// A reload.
    Reload,
    /// Back or forward, missing the back/forward cache.
    BackForward,
    /// A page prerendered ahead and then shown.
    Prerender,
}

impl LoadKind {
    /// The name in files, reports and telemetry.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            LoadKind::Navigate => "navigate",
            LoadKind::Reload => "reload",
            LoadKind::BackForward => "back_forward",
            LoadKind::Prerender => "prerender",
        }
    }
}

/// A part of a load's time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// From the navigation starting to the fetch: unloading the old page,
    /// redirects and the browser's own work.
    Start,
    /// Looking up the host's address.
    Dns,
    /// Connecting, TLS included.
    Connect,
    /// From sending the request to the first byte back.
    Server,
    /// Receiving the rest of the response.
    Download,
    /// From the first byte to the first paint: parsing, scripts, style and layout.
    Render,
    /// From the start to the first contentful paint.
    FirstPaint,
    /// From the start to the largest contentful paint seen by the load event.
    LargestPaint,
    /// From the start to the end of the load event.
    Loaded,
}

impl Phase {
    /// Every phase, in the order a load runs.
    pub const ALL: [Phase; 9] = [
        Phase::Start,
        Phase::Dns,
        Phase::Connect,
        Phase::Server,
        Phase::Download,
        Phase::Render,
        Phase::FirstPaint,
        Phase::LargestPaint,
        Phase::Loaded,
    ];

    /// The name in files, reports and telemetry.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Phase::Start => "start",
            Phase::Dns => "dns",
            Phase::Connect => "connect",
            Phase::Server => "server",
            Phase::Download => "download",
            Phase::Render => "render",
            Phase::FirstPaint => "first_paint",
            Phase::LargestPaint => "largest_paint",
            Phase::Loaded => "loaded",
        }
    }
}

/// What one document's load reports. Phases the page could not time are left out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageLoad {
    /// How it came to load.
    #[serde(default)]
    pub kind: LoadKind,
    /// Whether the response came from the HTTP cache.
    #[serde(default)]
    pub cached: bool,
    /// Whether the document was prefetched ahead, by link ahead's speculation rule.
    #[serde(default)]
    pub prefetched: bool,
    /// Each phase it timed, in milliseconds.
    #[serde(default)]
    pub phases: BTreeMap<Phase, u32>,
}

/// One site's loads.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadTally {
    /// Documents that reported.
    pub count: u64,
    /// By how they came to load.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub kinds: BTreeMap<LoadKind, u64>,
    /// Responses from the HTTP cache.
    #[serde(default)]
    pub cached: u64,
    /// Each phase's times.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub phases: BTreeMap<Phase, Histogram>,
}

impl LoadTally {
    /// Counts one load.
    pub fn record(&mut self, load: &PageLoad) {
        self.count += 1;
        *self.kinds.entry(load.kind).or_default() += 1;
        self.cached += u64::from(load.cached);
        for (phase, ms) in &load.phases {
            self.phases
                .entry(*phase)
                .or_default()
                .record(Duration::from_millis((*ms).into()));
        }
    }

    /// Adds `other` into this one.
    pub fn merge(&mut self, other: &LoadTally) {
        self.count += other.count;
        for (kind, n) in &other.kinds {
            *self.kinds.entry(*kind).or_default() += n;
        }
        self.cached += other.cached;
        for (phase, h) in &other.phases {
            self.phases.entry(*phase).or_default().merge(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scripts_report_reads_as_a_load() -> Result<(), serde_json::Error> {
        let json =
            r#"{"kind":"back_forward","cached":true,"phases":{"server":120,"first_paint":480}}"#;
        let load: PageLoad = serde_json::from_str(json)?;
        assert_eq!(load.kind, LoadKind::BackForward);
        assert!(load.cached);
        assert_eq!(load.phases[&Phase::Server], 120);
        assert!(!load.phases.contains_key(&Phase::Dns));
        Ok(())
    }

    #[test]
    fn loads_sum_by_kind_and_phase() {
        let mut t = LoadTally::default();
        let mut load = PageLoad::default();
        load.phases.insert(Phase::FirstPaint, 300);
        t.record(&load);
        load.kind = LoadKind::Prerender;
        load.phases.insert(Phase::FirstPaint, 10);
        t.record(&load);
        let mut sum = LoadTally::default();
        sum.merge(&t);
        sum.merge(&t);
        assert_eq!(sum.count, 4);
        assert_eq!(sum.kinds[&LoadKind::Prerender], 2);
        assert_eq!(sum.phases[&Phase::FirstPaint].count, 4);
        assert_eq!(sum.phases[&Phase::FirstPaint].max_us, 300_000);
    }

    #[test]
    fn names_match_the_serialized_form() -> Result<(), serde_json::Error> {
        for phase in Phase::ALL {
            assert_eq!(
                serde_json::to_string(&phase)?,
                format!("\"{}\"", phase.name())
            );
        }
        Ok(())
    }
}
