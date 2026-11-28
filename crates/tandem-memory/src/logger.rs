//! A background thread that logs this process tree's memory now and then.
//!
//! Every sample logs at debug under `tandem::perf` as `what=memory`. Each time the
//! total first passes another [`STEP`], it also logs at info, so growth shows in
//! everyday logs.

use std::thread::JoinHandle;
use std::time::Duration;

use crate::format::whole_megabytes;
use crate::report::{MemoryReport, Role};

/// The total logs at info each time it passes another multiple of this.
const STEP: u64 = 256 << 20;

/// Samples this process and its children every `every`, on a thread of its own,
/// for as long as the process runs.
pub fn spawn_logger(every: Duration) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("tandem-memory".to_owned())
        .spawn(move || {
            let mut band = 0;
            loop {
                std::thread::sleep(every);
                match crate::measure_self() {
                    Ok(report) => band = log(&report, band),
                    Err(error) => {
                        tracing::warn!(%error, "memory sampling stopped");
                        return;
                    }
                }
            }
        })
}

/// Logs one sample and returns the highest band the total has reached.
fn log(report: &MemoryReport, band: u64) -> u64 {
    let total = report.total();
    let mb = |role| whole_megabytes(report.role(role).footprint);
    let fields = (
        whole_megabytes(total),
        mb(Role::Browser),
        mb(Role::Renderer),
        report.role(Role::Renderer).count,
        mb(Role::Gpu),
        mb(Role::Utility),
        mb(Role::Plugin) + mb(Role::Other),
    );
    let (total_mb, browser_mb, renderer_mb, renderers, gpu_mb, utility_mb, other_mb) = fields;
    let now = total / STEP;
    if now > band {
        tracing::info!(
            target: "tandem::perf",
            what = "memory",
            total_mb, browser_mb, renderer_mb, renderers, gpu_mb, utility_mb, other_mb,
            "memory passed {} MB",
            whole_megabytes(now * STEP)
        );
    } else {
        tracing::debug!(
            target: "tandem::perf",
            what = "memory",
            total_mb, browser_mb, renderer_mb, renderers, gpu_mb, utility_mb, other_mb,
            "memory"
        );
    }
    band.max(now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{ProcessSample, Usage};

    fn of(mb: u64) -> MemoryReport {
        MemoryReport {
            root: 1,
            name: "t".to_owned(),
            processes: vec![ProcessSample {
                pid: 1,
                parent: 0,
                name: "t".to_owned(),
                role: Role::Browser,
                service: None,
                usage: Usage {
                    footprint: mb << 20,
                    peak: mb << 20,
                },
            }],
        }
    }

    #[test]
    fn the_band_only_rises() {
        assert_eq!(log(&of(100), 0), 0);
        assert_eq!(log(&of(600), 0), 2);
        assert_eq!(log(&of(300), 2), 2);
    }
}
