//! `tandem-memory`: how much memory a browser uses.
//!
//! A browser is a tree of processes. This crate finds a tree by its root, reads each
//! process's physical footprint, the number Activity Monitor shows as Memory, and
//! groups the processes by role: browser, renderer, GPU, utility. It works for
//! tandem and for any other Chromium style browser, so the two can be compared.
//!
//! [`history`] keeps samples through time, one file per day. [`system`] reads the
//! whole Mac's memory, and [`feel`] what tandem's savings cost the human: tabs that
//! load again when they come back, and back steps the cache missed.
//!
//! [`report`] is plain data with tests. The process list comes from the OS, which
//! only macOS supports for now.

#![cfg_attr(target_os = "macos", allow(unsafe_code))] // libproc and sysctl calls.

#[cfg(target_os = "macos")]
mod darwin;
pub mod feel;
pub mod format;
pub mod history;
mod logger;
mod pressure;
mod relief;
pub mod report;
pub mod system;
mod unload;

pub use history::{Tabs, note_switch, note_tabs};
pub use logger::spawn_logger;
pub use pressure::{PRESSURE_ENV, Pressure, pressure, pretend};
pub use relief::{SETTLE as RELIEF_SETTLE, log_relief};
pub use report::{Measured, MemoryReport, ProcessInfo, ProcessSample, Role, RoleTotal, Usage};
pub use unload::{SETTLE as UNLOAD_SETTLE, log_unload};

/// Errors from reading process memory.
#[derive(Debug, thiserror::Error)]
pub enum MemoryError {
    /// The OS refused a process call.
    #[error("{call} failed: {source}")]
    Os {
        /// The libproc call that failed.
        call: &'static str,
        /// The OS error.
        source: std::io::Error,
    },
    /// The root process is not running, or this user cannot read it.
    #[error("no process {0}")]
    NoProcess(i32),
    /// Reading process memory is not built for this OS.
    #[error("reading process memory is only supported on macOS")]
    Unsupported,
}

/// Measures the process tree rooted at `root`.
pub fn measure(root: i32) -> Result<MemoryReport, MemoryError> {
    let all = processes()?;
    MemoryReport::build(root, &all, read).ok_or(MemoryError::NoProcess(root))
}

/// Measures this process and every process it started.
pub fn measure_self() -> Result<MemoryReport, MemoryError> {
    measure(i32::try_from(std::process::id()).unwrap_or(i32::MAX))
}

/// Measures every tree whose root executable is named one of `names`, such as
/// `tandem-shell` or `Google Chrome`. A match whose parent also matches is part
/// of its parent's tree, not a tree of its own.
pub fn measure_named(names: &[&str]) -> Result<Vec<MemoryReport>, MemoryError> {
    let all = processes()?;
    let roots = report::roots(&all, |name| names.contains(&name));
    Ok(roots
        .into_iter()
        .filter_map(|root| MemoryReport::build(root, &all, read))
        .collect())
}

/// How long ago this process started, from the kernel's record of its start.
/// Launch timing measures from here, so time before `main` counts too.
#[cfg(target_os = "macos")]
#[must_use]
pub fn process_age() -> Option<std::time::Duration> {
    let started = darwin::started(i32::try_from(std::process::id()).ok()?)?;
    std::time::SystemTime::now().duration_since(started).ok()
}

/// How long ago this process started. Not supported off macOS.
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn process_age() -> Option<std::time::Duration> {
    None
}

/// Every running process of the current user, with its parent and executable name.
#[cfg(target_os = "macos")]
pub fn processes() -> Result<Vec<ProcessInfo>, MemoryError> {
    darwin::processes()
}

#[cfg(target_os = "macos")]
fn read(pid: i32) -> Option<Measured> {
    Some(Measured {
        usage: darwin::usage(pid)?,
        args: darwin::args(pid),
    })
}

/// Every running process of the current user. Not supported off macOS.
#[cfg(not(target_os = "macos"))]
pub fn processes() -> Result<Vec<ProcessInfo>, MemoryError> {
    Err(MemoryError::Unsupported)
}

#[cfg(not(target_os = "macos"))]
fn read(_pid: i32) -> Option<Measured> {
    None
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn measures_the_test_process() -> Result<(), MemoryError> {
        let report = measure_self()?;
        assert_eq!(report.processes[0].role, Role::Browser);
        assert!(report.total() > 0);
        Ok(())
    }

    #[test]
    fn the_test_process_has_an_age() {
        let age = process_age();
        assert!(age.is_some_and(|age| age < std::time::Duration::from_secs(3600)));
    }
}
