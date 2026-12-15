//! What a cache relief gives back.
//!
//! [`log_relief`] samples this process tree, has the relief sent, samples again
//! once things settle, and keeps both as a [`Note::Relief`] for
//! `just mem-history`. It also logs them at debug under `tandem::perf` as
//! `what=memory relief`.

use std::thread::JoinHandle;
use std::time::Duration;

use crate::feel::{Note, Relief};
use crate::format::whole_megabytes;
use crate::report::{MemoryReport, Role};

/// How long to wait after a relief before the second sample.
pub const SETTLE: Duration = Duration::from_secs(5);

/// On a thread of its own: samples this process tree, calls `send`, which should
/// send the relief, then samples again after `settle` and notes both. If the first
/// sample fails, `send` still runs.
pub fn log_relief(
    relief: Relief,
    settle: Duration,
    send: impl FnOnce() + Send + 'static,
) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("tandem-memory-relief".to_owned())
        .spawn(move || {
            let before = crate::measure_self();
            send();
            let Ok(before) = before else {
                return;
            };
            std::thread::sleep(settle);
            let Ok(after) = crate::measure_self() else {
                return;
            };
            let pid = i32::try_from(std::process::id()).unwrap_or(0);
            let note = note(relief, &before, &after, crate::history::now(), pid);
            if let Note::Relief {
                browser_before_mb,
                browser_after_mb,
                total_before_mb,
                total_after_mb,
                ..
            } = note
            {
                tracing::debug!(
                    target: "tandem::perf",
                    what = "memory relief",
                    relief = relief.label(),
                    browser_before_mb,
                    browser_after_mb,
                    total_before_mb,
                    total_after_mb,
                    "memory around a cache relief"
                );
            }
            crate::feel::note(note);
        })
}

/// The note for a relief between two samples.
fn note(relief: Relief, before: &MemoryReport, after: &MemoryReport, at: u64, pid: i32) -> Note {
    let browser = |r: &MemoryReport| whole_megabytes(r.role(Role::Browser).footprint);
    Note::Relief {
        at,
        pid,
        relief,
        browser_before_mb: browser(before),
        browser_after_mb: browser(after),
        total_before_mb: whole_megabytes(before.total()),
        total_after_mb: whole_megabytes(after.total()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{ProcessSample, Usage};

    fn report(browser: u64, renderer: u64) -> MemoryReport {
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
        MemoryReport {
            root: 1,
            name: "t".to_owned(),
            processes: vec![
                process(1, Role::Browser, browser),
                process(2, Role::Renderer, renderer),
            ],
        }
    }

    #[test]
    fn the_note_keeps_the_browser_and_the_tree_before_and_after() {
        let note = note(Relief::Front, &report(180, 300), &report(90, 260), 5, 9);
        assert_eq!(
            note,
            Note::Relief {
                at: 5,
                pid: 9,
                relief: Relief::Front,
                browser_before_mb: 180,
                browser_after_mb: 90,
                total_before_mb: 480,
                total_after_mb: 350,
            }
        );
    }
}
