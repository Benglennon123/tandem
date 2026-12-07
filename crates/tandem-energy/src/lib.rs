//! `tandem-energy`: how much energy a browser's processes use.
//!
//! macOS counts, for every process, the energy its threads spent on the CPU, its
//! CPU time and how often it woke the CPU. This crate reads those counters for
//! each process in a browser's tree, through `proc_pid_rusage` with
//! `RUSAGE_INFO_V6`, which needs no root. [`tandem_memory`] finds the tree and
//! each process's role. Counters only grow, so a rate is the difference between
//! two snapshots over the time between them. [`window`] adds those differences
//! up by role.
//!
//! The energy is the CPU's. GPU work, the display and the window server's
//! compositing are not in any process's count.

#![cfg_attr(target_os = "macos", allow(unsafe_code))] // proc_pid_rusage and the timebase.

pub mod counters;
#[cfg(target_os = "macos")]
mod darwin;
pub mod format;
pub mod window;

pub use counters::{Counters, ProcessCounters, Snapshot};
pub use tandem_memory::Role;
pub use window::{RoleRate, Window};

/// Errors from reading process energy.
#[derive(Debug, thiserror::Error)]
pub enum EnergyError {
    /// Listing the process tree failed.
    #[error(transparent)]
    Tree(#[from] tandem_memory::MemoryError),
    /// Reading energy is not built for this OS.
    #[error("reading process energy is only supported on macOS")]
    Unsupported,
}

/// Reads the counters of the tree rooted at `root`. A process that exits between
/// listing and reading is left out.
pub fn snapshot(root: i32) -> Result<Snapshot, EnergyError> {
    let tree = tandem_memory::measure(root)?;
    Ok(Snapshot::of_tree(&tree, read))
}

/// Reads the counters of every tree whose root executable is named one of
/// `names`, as [`tandem_memory::measure_named`] finds them.
pub fn snapshot_named(names: &[&str]) -> Result<Vec<Snapshot>, EnergyError> {
    let trees = tandem_memory::measure_named(names)?;
    Ok(trees
        .iter()
        .map(|tree| Snapshot::of_tree(tree, read))
        .collect())
}

#[cfg(target_os = "macos")]
fn read(pid: i32) -> Option<Counters> {
    darwin::counters(pid)
}

#[cfg(not(target_os = "macos"))]
fn read(_pid: i32) -> Option<Counters> {
    None
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn this_process_uses_cpu_time_and_energy() -> Result<(), EnergyError> {
        let me = i32::try_from(std::process::id()).unwrap_or(i32::MAX);
        let before = snapshot(me)?;
        // Spin a little, so the counters move.
        let mut x = 0u64;
        for i in 0..20_000_000u64 {
            x = x.wrapping_add(i * i);
        }
        std::hint::black_box(x);
        let after = snapshot(me)?;
        let mut window = Window::default();
        window.add(&before, &after, 1.0);
        let total = window.total();
        assert!(total.cpu_percent > 0.0, "{total:?}");
        // A virtual Mac, such as a CI runner, reports no energy at all.
        if !in_virtual_machine() {
            assert!(total.milliwatts > 0.0, "{total:?}");
        }
        Ok(())
    }

    fn in_virtual_machine() -> bool {
        std::process::Command::new("/usr/sbin/sysctl")
            .args(["-n", "kern.hv_vmm_present"])
            .output()
            .is_ok_and(|out| out.stdout.trim_ascii() == b"1")
    }
}
