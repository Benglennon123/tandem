//! Performance telemetry from the chrome: page load times and resource samples.
//!
//! A load is timed from the tab starting to load to it stopping, in normal windows
//! only. Times are summed up in [`LoadTimes`] and go out as one `page_loads` event
//! with each resource sample, never one event per page. No URL is kept.
//!
//! A resource sample counts windows and tabs on the main thread. Memory is read on
//! another thread, since it walks the process tree. See docs/telemetry.md.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use tandem_core::TabId;
use tandem_memory::Role;
use tandem_memory::format::whole_megabytes;
use tandem_telemetry::{Event, LoadTimes, MemoryMb, Resources, SampleReason};
use tandem_ui_mac::mac::BrowserWindows;
use tandem_ui_mac::model::PageCounts;

/// Minutes of the unload check between resource samples.
const SAMPLE_EVERY: u64 = 15;
/// The minute of the first sample, so a short session still sends one.
const FIRST_SAMPLE: u64 = 5;
/// A load still going after this long is dropped, so a tab closed mid-load does
/// not stay in the map.
const GIVE_UP: Duration = Duration::from_secs(300);

/// A load in flight.
struct Load {
    began: Instant,
    failed: bool,
}

thread_local! {
    /// Loads in flight, by tab.
    static LOADING: RefCell<HashMap<TabId, Load>> = RefCell::new(HashMap::new());
    /// Finished loads since the last `page_loads` event.
    static TIMES: RefCell<LoadTimes> = RefCell::new(LoadTimes::default());
}

/// A tab in a normal window started or stopped loading.
pub(super) fn loading_changed(tab: TabId, loading: bool) {
    if !tandem_telemetry::usage_allowed() {
        return;
    }
    LOADING.with(|l| {
        let mut l = l.borrow_mut();
        if loading {
            l.entry(tab).or_insert_with(|| Load {
                began: Instant::now(),
                failed: false,
            });
        } else if let Some(load) = l.remove(&tab)
            && !load.failed
        {
            TIMES.with(|t| t.borrow_mut().add(load.began.elapsed()));
        }
    });
}

/// A tab's load failed. `page_load_failed` counts it, so its time is left out.
pub(super) fn load_failed(tab: TabId) {
    LOADING.with(|l| {
        if let Some(load) = l.borrow_mut().get_mut(&tab) {
            load.failed = true;
        }
    });
}

/// True when the unload check's `minute` is one to sample resources on.
pub(super) fn sample_due(minute: u64) -> bool {
    minute >= FIRST_SAMPLE && (minute - FIRST_SAMPLE).is_multiple_of(SAMPLE_EVERY)
}

/// This process tree's memory by role, or None if it could not be read. Slow
/// enough to keep off the main thread.
pub(super) fn memory() -> Option<MemoryMb> {
    let report = match tandem_memory::measure_self() {
        Ok(report) => report,
        Err(error) => {
            tracing::debug!(%error, "no memory for the resource sample");
            return None;
        }
    };
    let mb = |role| whole_megabytes(report.role(role).footprint);
    Some(MemoryMb {
        total: whole_megabytes(report.total()),
        browser: mb(Role::Browser),
        renderer: mb(Role::Renderer),
        renderers: report.role(Role::Renderer).count,
        gpu: mb(Role::Gpu),
        utility: mb(Role::Utility),
        other: mb(Role::Plugin) + mb(Role::Other),
    })
}

/// Sends the load times so far and a resource sample with `memory`, read
/// beforehand off the main thread. Call on the main thread.
pub(super) fn sample(windows: &BrowserWindows, memory: Option<MemoryMb>) {
    if let Some(counts) = counts(windows, SampleReason::Periodic) {
        tandem_telemetry::record(Event::ResourcesSampled(Resources { memory, ..counts }));
        super::daily::send_if_due(windows);
    }
}

/// Sends the last load times and resource sample as tandem quits. Counts are
/// taken now. Memory is read on a thread of its own, so quitting does not wait.
pub(super) fn sample_on_quit(windows: &BrowserWindows) {
    let Some(counts) = counts(windows, SampleReason::Quit) else {
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("tandem-resources".to_owned())
        .spawn(move || {
            let memory = memory();
            tandem_telemetry::record(Event::ResourcesSampled(Resources { memory, ..counts }));
        });
    if let Err(error) = spawned {
        tracing::debug!(%error, "quit sample sent without memory");
        tandem_telemetry::record(Event::ResourcesSampled(counts));
    }
}

/// Sends the load times so far, and counts windows and tabs. None while usage
/// telemetry is off.
fn counts(windows: &BrowserWindows, reason: SampleReason) -> Option<Resources> {
    if !tandem_telemetry::usage_allowed() {
        return None;
    }
    LOADING.with(|l| {
        l.borrow_mut()
            .retain(|_, load| load.began.elapsed() < GIVE_UP)
    });
    if let Some(loads) = TIMES.with(|t| t.borrow_mut().take()) {
        tandem_telemetry::record(loads);
    }
    if let Some(reloads) = super::reloads::event() {
        tandem_telemetry::record(reloads);
    }
    let mut pages = PageCounts::default();
    let mut window_count = 0;
    windows.each(|chrome| {
        pages += chrome.page_counts();
        window_count += 1;
    });
    Some(Resources {
        reason,
        windows: window_count,
        tabs: pages.open,
        loaded_tabs: pages.views,
        memory: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_at_five_minutes_then_every_fifteen() {
        let due: Vec<u64> = (0..60).filter(|m| sample_due(*m)).collect();
        assert_eq!(due, [5, 20, 35, 50]);
    }
}
