//! Under memory pressure, unload the hidden tabs that hold the most memory.
//!
//! Chromium in a browser such as Chrome discards tabs when the system runs short of
//! memory. CEF leaves that to the app. Each minute check reads the pressure macOS
//! reports. Under warning, each window unloads its largest hidden tab, and under
//! critical its three largest, without waiting for the usual time off screen. A tab
//! must have been hidden for a minute and hold at least 32 MB. See
//! `tandem_ui_mac::model::unload` and docs/performance.md.

use std::cell::Cell;
use std::collections::HashMap;

use tandem_memory::Pressure;
use tandem_ui_mac::mac::BrowserWindows;

/// The pressure and each process's footprint in bytes, read off the main thread.
pub(super) struct Reading {
    level: Pressure,
    sizes: HashMap<i32, u64>,
}

thread_local! {
    /// The level at the last check, to log changes once.
    static LAST: Cell<Pressure> = const { Cell::new(Pressure::Normal) };
}

/// Reads the pressure, and if there is any, every process's footprint. Runs on the
/// timer thread, since measuring reads every process.
pub(super) fn read() -> Option<Reading> {
    let level = tandem_memory::pressure();
    if level == Pressure::Normal {
        return Some(Reading {
            level,
            sizes: HashMap::new(),
        });
    }
    let report = match tandem_memory::measure_self() {
        Ok(report) => report,
        Err(error) => {
            tracing::debug!(%error, "memory pressure: cannot measure");
            return None;
        }
    };
    let sizes = report
        .processes
        .iter()
        .map(|p| (p.pid, p.usage.footprint))
        .collect();
    Some(Reading { level, sizes })
}

/// How many tabs each window unloads at `level`.
fn per_window(level: Pressure) -> usize {
    match level {
        Pressure::Normal => 0,
        Pressure::Warn => 1,
        Pressure::Critical => 3,
    }
}

/// Unloads the largest hidden tabs in every window under pressure. Returns how
/// many unloaded. Runs on the main thread.
pub(super) fn relieve(windows: &BrowserWindows, reading: Option<&Reading>) -> usize {
    let Some(reading) = reading else {
        return 0;
    };
    let was = LAST.with(|l| l.replace(reading.level));
    if was != reading.level {
        tracing::info!(target: "tandem::perf", what = "memory pressure", level = ?reading.level, "memory pressure changed");
    }
    let count = per_window(reading.level);
    if count == 0 {
        return 0;
    }
    crate::last_frames::forget_all("memory pressure");
    crate::picture_book::memory_pressure();
    crate::ghost_history::forget_all("memory pressure");
    let mut unloaded = 0;
    windows.each(|chrome| unloaded += chrome.unload_largest_tabs(&reading.sizes, count));
    unloaded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn more_pressure_unloads_more() {
        assert_eq!(per_window(Pressure::Normal), 0);
        assert!(per_window(Pressure::Warn) < per_window(Pressure::Critical));
    }
}
