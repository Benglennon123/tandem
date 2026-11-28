//! Whether unloading idle tabs gives memory back.
//!
//! An unloaded tab closes its Chromium browser, and its renderer exits a moment
//! later if no other tab shares it. [`log_unload`] samples the process tree as the
//! tabs unload and again once things settle, and logs both at debug under
//! `tandem::perf` as `what=memory unload`. The second line has `freed_mb` and
//! `per_tab_mb`, so a dogfooding session shows what one idle tab costs.

use std::thread::JoinHandle;
use std::time::Duration;

use crate::format::whole_megabytes;
use crate::report::{MemoryReport, Role};

/// How long to wait for renderers to exit before the second sample.
pub const SETTLE: Duration = Duration::from_secs(5);

/// Samples this process tree now and again after `settle`, on a thread of its
/// own, and logs what unloading `tabs` tabs freed.
pub fn log_unload(tabs: usize, settle: Duration) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("tandem-memory-unload".to_owned())
        .spawn(move || {
            let Ok(before) = crate::measure_self() else {
                return;
            };
            log(&before, tabs, "unloading", None);
            std::thread::sleep(settle);
            if let Ok(after) = crate::measure_self() {
                log(&after, tabs, "settled", Some(&before));
            }
        })
}

/// Logs one sample. With `before`, also what was freed since.
fn log(report: &MemoryReport, tabs: usize, phase: &'static str, before: Option<&MemoryReport>) {
    let total_mb = whole_megabytes(report.total());
    let renderer = report.role(Role::Renderer);
    let renderer_mb = whole_megabytes(renderer.footprint);
    let renderers = renderer.count;
    let freed_mb = before.map_or(0, |b| freed_mb(b.total(), report.total()));
    let per_tab_mb = per_tab(freed_mb, tabs);
    tracing::debug!(
        target: "tandem::perf",
        what = "memory unload",
        phase,
        tabs,
        total_mb,
        renderer_mb,
        renderers,
        freed_mb,
        per_tab_mb,
        "memory around unloading"
    );
}

/// Megabytes freed going from `before` to `after` bytes. Negative if it grew.
fn freed_mb(before: u64, after: u64) -> i64 {
    let mb = |bytes: u64| i64::try_from(whole_megabytes(bytes)).unwrap_or(i64::MAX);
    mb(before) - mb(after)
}

/// Megabytes freed per unloaded tab, rounded down.
fn per_tab(freed_mb: i64, tabs: usize) -> i64 {
    let tabs = i64::try_from(tabs).unwrap_or(i64::MAX);
    if tabs == 0 { 0 } else { freed_mb / tabs }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freed_is_before_minus_after() {
        assert_eq!(freed_mb(300 << 20, 100 << 20), 200);
        assert_eq!(freed_mb(100 << 20, 150 << 20), -50);
    }

    #[test]
    fn per_tab_splits_what_was_freed() {
        assert_eq!(per_tab(200, 4), 50);
        assert_eq!(per_tab(200, 0), 0);
        assert_eq!(per_tab(-30, 3), -10);
    }
}
