//! The plain data behind the performance and agent events, and the running tally
//! of page load times.
//!
//! Everything here is a count, a duration or a name we chose. Load times are
//! summed up in [`LoadTimes`] and sent as one `page_loads` event now and then, so
//! a busy session never sends one event per page.

use std::time::Duration;

use crate::Event;

/// How long the launch took, from process start. Every time is in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Launch {
    /// The latest phase: the launch as a whole.
    pub launch_ms: u64,
    /// Chromium's browser context being ready.
    pub cef_ms: u64,
    /// The first window being on screen.
    pub window_ms: u64,
    /// The active tab's first commit, or its first failure. None with no tab open.
    pub first_page_ms: Option<u64>,
    /// True when the active tab's first load failed.
    pub first_page_failed: bool,
    /// The MCP socket being bound. None when it failed.
    pub mcp_ms: Option<u64>,
    /// Rebuilding the saved session. None on a fresh profile.
    pub restore_ms: Option<u64>,
    /// Tabs restored, Essentials and pinned tabs included.
    pub tabs: usize,
    /// Spaces restored.
    pub spaces: usize,
    /// True when the first window took over its budget.
    pub slow: bool,
}

/// Why a resource sample was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleReason {
    /// The regular sample while tandem runs.
    Periodic,
    /// The last sample, as tandem quits.
    Quit,
}

impl SampleReason {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Periodic => "periodic",
            Self::Quit => "quit",
        }
    }
}

/// The memory of tandem's process tree by role, in whole megabytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemoryMb {
    /// Every process together.
    pub total: u64,
    /// The browser process: chrome and broker.
    pub browser: u64,
    /// Every Chromium renderer together.
    pub renderer: u64,
    /// How many renderers run.
    pub renderers: usize,
    /// Chromium's GPU process.
    pub gpu: u64,
    /// Chromium's utility processes.
    pub utility: u64,
    /// Plugin and other helpers.
    pub other: u64,
}

/// What tandem holds open, and the memory it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resources {
    /// Why the sample was taken.
    pub reason: SampleReason,
    /// Open browser windows.
    pub windows: usize,
    /// Open tabs in every window.
    pub tabs: usize,
    /// Tabs whose page is loaded. Unloaded and never shown tabs are not.
    pub loaded_tabs: usize,
    /// Memory by role. None when reading it failed.
    pub memory: Option<MemoryMb>,
}

/// The agent's last tool call on a tab, when the human takes it over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastTool {
    /// The tool's name, such as `click`.
    pub tool: String,
    /// Milliseconds from that call to the takeover.
    pub ago_ms: u64,
}

/// Page load times since the last `page_loads` event, as bucket counts and a few
/// percentiles.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LoadSummary {
    /// Loads counted.
    pub loads: u64,
    /// The median load, in milliseconds.
    pub p50_ms: u64,
    /// The 90th percentile load, in milliseconds.
    pub p90_ms: u64,
    /// The slowest load, in milliseconds.
    pub max_ms: u64,
    /// Loads under 1 s.
    pub under_1s: u64,
    /// Loads from 1 s to under 3 s.
    pub under_3s: u64,
    /// Loads from 3 s to under 10 s.
    pub under_10s: u64,
    /// Loads of 10 s or more.
    pub over_10s: u64,
}

/// Where a hung main thread was, as `responsiveness_sampled` names it.
pub const HANG_PLACES: [&str; 7] = [
    "waiting",
    "tandem",
    "chromium",
    "appkit",
    "system",
    "unsampled",
    "stalled",
];

/// How responsive tandem was since the last `responsiveness_sampled` event. Counts
/// and milliseconds, plus where the longest felt hang sat and, when that was in
/// tandem's code, its Rust module. See docs/performance.md, Responsiveness.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Responsiveness {
    /// Interactions timed to a frame: chrome actions and page interactions.
    pub interactions: u64,
    /// The share of them under 50 ms, in whole percent.
    pub instant_pct: u64,
    /// Clicks, keys, scrolls and gestures dispatched.
    pub input_events: u64,
    /// Input events over one 120 Hz frame in lag or dispatch.
    pub slow_inputs: u64,
    /// The 95th percentile input lag, across kinds, in milliseconds.
    pub input_lag_p95_ms: u64,
    /// Chrome actions that showed a frame.
    pub actions: u64,
    /// The median chrome action, input to frame.
    pub action_p50_ms: u64,
    /// The 95th percentile chrome action.
    pub action_p95_ms: u64,
    /// Main thread hangs over 100 ms.
    pub hangs: u64,
    /// The longest hang.
    pub hang_max_ms: u64,
    /// Hangs while tandem was the active app with a window on screen.
    pub hangs_front: u64,
    /// The longest of them.
    pub hang_front_max_ms: u64,
    /// Hangs by where the main thread was, in the order of [`HANG_PLACES`].
    pub hang_places: [u64; HANG_PLACES.len()],
    /// Where the longest kept hang in front sat, from [`HANG_PLACES`].
    pub hang_front_place: Option<&'static str>,
    /// Its Rust module, such as `tandem_ui_mac::mac::controller`, when it sat in
    /// tandem's code. Never a path, symbol of a site, or anything typed.
    pub hang_front_module: Option<String>,
    /// Page views that reported.
    pub page_views: u64,
    /// The 75th percentile page INP across views, in milliseconds. None without one.
    pub inp_p75_ms: Option<u64>,
}

/// The parts of a page load `load_phases` times, in the order a load runs.
pub const LOAD_PHASES: [&str; 9] = [
    "start",
    "dns",
    "connect",
    "server",
    "download",
    "render",
    "first_paint",
    "largest_paint",
    "loaded",
];

/// Where page load time went since the last `load_phases` event, from each
/// page's own Navigation Timing and paint timing. Counts and milliseconds only,
/// never a site. See docs/performance.md, Page loads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LoadPhases {
    /// Documents the human waited on that reported a load.
    pub loads: u64,
    /// Of them, reloads.
    pub reloads: u64,
    /// Back or forward steps the back/forward cache missed.
    pub back_forward: u64,
    /// Pages prerendered ahead, then shown.
    pub prerendered: u64,
    /// Responses from the HTTP cache.
    pub cached: u64,
    /// Each phase's median and 90th percentile in milliseconds, in the order of
    /// [`LOAD_PHASES`]. None for a phase no load timed.
    pub phases: [Option<(u64, u64)>; 9],
}

/// How a page the human waited on can be served, in the order `pages_served`
/// lists them. See docs/performance.md, Pages served.
pub const SERVED_SOURCES: [&str; 9] = [
    "ahead_commandbar",
    "ahead_hover",
    "prerender",
    "prefetch",
    "bfcache",
    "frame",
    "http_cache",
    "warm",
    "cold",
];

/// How the pages the human waited on were served since the last `pages_served`
/// event, and the wait on each source. Counts and milliseconds only, never a site.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PagesServed {
    /// Pages served by each source, in the order of [`SERVED_SOURCES`].
    pub counts: [u64; 9],
    /// Each source's median and 90th percentile wait in milliseconds, in the same
    /// order. None for a source that served nothing, or whose wait is not timed.
    pub waits: [Option<(u64, u64)>; 9],
}

/// What tandem's memory savings cost the human since the last `tab_reloads`
/// event: tabs that unloaded and loaded again when the human came back, back and
/// forward steps the back/forward cache missed, and how often the Mac itself was
/// short of memory. Counts, megabytes and milliseconds only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reloads {
    /// Tabs unloaded after their time off screen.
    pub unloads_idle: u64,
    /// Tabs unloaded under memory pressure.
    pub unloads_pressure: u64,
    /// Megabytes idle unloads freed. Negative if the total grew meanwhile.
    pub freed_mb_idle: i64,
    /// Megabytes pressure unloads freed.
    pub freed_mb_pressure: i64,
    /// Returns to a tab that had unloaded after its time off screen.
    pub returns_idle: u64,
    /// Returns to a tab that had unloaded under pressure.
    pub returns_pressure: u64,
    /// The median wait on a return, until the page finished loading.
    pub return_p50_ms: u64,
    /// The 90th percentile wait on a return.
    pub return_p90_ms: u64,
    /// Switches to a tab shown before.
    pub switches: u64,
    /// Back and forward steps.
    pub steps: u64,
    /// Steps the back/forward cache missed, so the page loaded again.
    pub step_misses: u64,
    /// The median wait on a missed step.
    pub step_miss_p50_ms: u64,
    /// Minutes macOS reported warning memory pressure.
    pub warn_minutes: u64,
    /// Minutes macOS reported critical memory pressure.
    pub critical_minutes: u64,
    /// Megabytes the Mac swapped out to disk.
    pub swapped_out_mb: u64,
}

impl Reloads {
    /// The median and 90th percentile of `ms`, 0 when empty.
    #[must_use]
    pub fn percentiles(mut ms: Vec<u64>) -> (u64, u64) {
        if ms.is_empty() {
            return (0, 0);
        }
        ms.sort_unstable();
        (percentile(&ms, 50), percentile(&ms, 90))
    }
}

/// Most loads kept for the percentiles between two summaries. Buckets count all.
const KEEP: usize = 2000;

/// A running tally of page load times. Plain data: the caller times each load
/// and takes a summary when it sends one.
#[derive(Debug, Clone, Default)]
pub struct LoadTimes {
    kept: Vec<u64>,
    summary: LoadSummary,
}

impl LoadTimes {
    /// Counts one finished load.
    pub fn add(&mut self, took: Duration) {
        let ms = u64::try_from(took.as_millis()).unwrap_or(u64::MAX);
        let s = &mut self.summary;
        s.loads += 1;
        s.max_ms = s.max_ms.max(ms);
        match ms {
            0..1000 => s.under_1s += 1,
            1000..3000 => s.under_3s += 1,
            3000..10_000 => s.under_10s += 1,
            _ => s.over_10s += 1,
        }
        if self.kept.len() < KEEP {
            self.kept.push(ms);
        }
    }

    /// The `page_loads` event for every load since the last call, and a fresh
    /// tally. None when nothing loaded.
    pub fn take(&mut self) -> Option<Event> {
        let mut taken = std::mem::take(self);
        if taken.summary.loads == 0 {
            return None;
        }
        taken.kept.sort_unstable();
        taken.summary.p50_ms = percentile(&taken.kept, 50);
        taken.summary.p90_ms = percentile(&taken.kept, 90);
        Some(Event::PageLoads(taken.summary))
    }
}

/// The `pct` percentile of sorted, non-empty `ms`, by nearest rank.
fn percentile(ms: &[u64], pct: usize) -> u64 {
    let rank = (ms.len() * pct).div_ceil(100).max(1);
    ms.get(rank - 1).copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn nothing_loaded_sends_nothing() {
        assert_eq!(LoadTimes::default().take(), None);
    }

    #[test]
    fn loads_fall_into_buckets_and_percentiles() {
        let mut t = LoadTimes::default();
        for n in [100, 200, 300, 400, 500, 600, 700, 800, 1500, 12_000] {
            t.add(ms(n));
        }
        let Some(Event::PageLoads(s)) = t.take() else {
            panic!("expected a summary");
        };
        assert_eq!(s.loads, 10);
        assert_eq!(
            (s.under_1s, s.under_3s, s.under_10s, s.over_10s),
            (8, 1, 0, 1)
        );
        assert_eq!((s.p50_ms, s.p90_ms, s.max_ms), (500, 1500, 12_000));
        assert_eq!(t.take(), None, "taking starts a fresh tally");
    }

    #[test]
    fn buckets_count_past_what_is_kept() {
        let mut t = LoadTimes::default();
        let mut added = 0_u64;
        while t.kept.len() < KEEP || added < 2010 {
            t.add(ms(50));
            added += 1;
        }
        let Some(Event::PageLoads(s)) = t.take() else {
            panic!("expected a summary");
        };
        assert_eq!(s.loads, added);
        assert!(added > 2000);
        assert_eq!(s.under_1s, s.loads);
    }
}
