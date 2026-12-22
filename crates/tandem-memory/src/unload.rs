//! Whether unloading idle tabs gives memory back.
//!
//! An unloaded tab closes its Chromium browser, and its renderer exits a moment
//! later if no other tab shares it. [`log_unload`] samples the process tree as the
//! tabs unload and again once things settle, and logs both at debug under
//! `tandem::perf` as `what=memory unload`. The second line has `freed_mb` and
//! `per_tab_mb`, so a dogfooding session shows what one idle tab costs.
//!
//! The total moves with everything else the browser does in those seconds, such as
//! another tab loading. So what each unload freed is kept as the memory of the
//! renderers that exited meanwhile, as a [`Note::Unload`] per reason, for
//! `just mem-history`. That leaves out GPU tiles the tabs held, so it reads low.

use std::thread::JoinHandle;
use std::time::Duration;

use crate::feel::{Note, Reason};
use crate::format::whole_megabytes;
use crate::report::{MemoryReport, Role};

/// How long to wait for renderers to exit before the second sample.
pub const SETTLE: Duration = Duration::from_secs(5);

/// Samples this process tree now and again after `settle`, on a thread of its
/// own, and logs what unloading the tabs freed. `tabs` counts them by
/// [`Reason::index`]: idle, pressure, then away.
pub fn log_unload(
    tabs: [usize; Reason::COUNT],
    settle: Duration,
) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("tandem-memory-unload".to_owned())
        .spawn(move || {
            let all = tabs.iter().sum();
            let Ok(before) = crate::measure_self() else {
                return;
            };
            log(&before, all, "unloading", None);
            std::thread::sleep(settle);
            if let Ok(after) = crate::measure_self() {
                log(&after, all, "settled", Some(&before));
                let freed = exited_mb(&before, &after);
                let pid = i32::try_from(std::process::id()).unwrap_or(0);
                for note in notes(tabs, freed, crate::history::now(), pid) {
                    crate::feel::note(note);
                }
            }
        })
}

/// One [`Note::Unload`] per reason that unloaded tabs, splitting `freed_mb` by
/// tab count.
fn notes(tabs: [usize; Reason::COUNT], freed_mb: i64, at: u64, pid: i32) -> Vec<Note> {
    let all = tabs.iter().sum();
    Reason::ALL
        .into_iter()
        .filter(|r| tabs[r.index()] > 0)
        .map(|reason| {
            let n = tabs[reason.index()];
            Note::Unload {
                at,
                pid,
                reason,
                tabs: n as u64,
                freed_mb: per_tab(freed_mb, all) * i64::try_from(n).unwrap_or(0),
            }
        })
        .collect()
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

/// Megabytes the renderers in `before` that are gone in `after` held.
fn exited_mb(before: &MemoryReport, after: &MemoryReport) -> i64 {
    let gone: u64 = before
        .processes
        .iter()
        .filter(|p| p.role == Role::Renderer)
        .filter(|p| !after.processes.iter().any(|a| a.pid == p.pid))
        .map(|p| p.usage.footprint)
        .sum();
    i64::try_from(whole_megabytes(gone)).unwrap_or(i64::MAX)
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
    fn only_renderers_that_exited_count_as_freed() {
        use crate::report::{ProcessSample, Usage};
        let process = |pid, role, mb: u64| ProcessSample {
            pid,
            parent: 1,
            name: "t".to_owned(),
            role,
            service: None,
            usage: Usage {
                footprint: mb << 20,
                peak: mb << 20,
            },
        };
        let report = |processes| MemoryReport {
            root: 1,
            name: "t".to_owned(),
            processes,
        };
        let before = report(vec![
            process(1, Role::Browser, 200),
            process(2, Role::Renderer, 150),
            process(3, Role::Renderer, 90),
            process(4, Role::Gpu, 300),
        ]);
        // Renderer 3 exited. A new tab's renderer and a grown GPU do not count.
        let after = report(vec![
            process(1, Role::Browser, 210),
            process(2, Role::Renderer, 170),
            process(5, Role::Renderer, 120),
            process(4, Role::Gpu, 400),
        ]);
        assert_eq!(exited_mb(&before, &after), 90);
    }

    #[test]
    fn a_mixed_check_splits_what_it_freed_by_tab_count() {
        let notes = notes([3, 1, 0], 400, 7, 9);
        let freed: Vec<_> = notes
            .iter()
            .map(|n| match n {
                Note::Unload {
                    reason,
                    tabs,
                    freed_mb,
                    ..
                } => (*reason, *tabs, *freed_mb),
                _ => (Reason::Idle, 0, 0),
            })
            .collect();
        assert_eq!(freed, [(Reason::Idle, 3, 300), (Reason::Pressure, 1, 100)]);
        assert_eq!(super::notes([0, 2, 0], 50, 0, 0).len(), 1);
    }

    #[test]
    fn per_tab_splits_what_was_freed() {
        assert_eq!(per_tab(200, 4), 50);
        assert_eq!(per_tab(200, 0), 0);
        assert_eq!(per_tab(-30, 3), -10);
    }
}
