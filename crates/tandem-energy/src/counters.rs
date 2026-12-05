//! Plain data for one reading of a tree: each process's counters, by role. No OS
//! calls, so it is tested anywhere.

use serde::{Deserialize, Serialize};
use tandem_memory::{MemoryReport, Role};

/// What the kernel has counted for one process since it started. Every field only
/// grows while the process runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counters {
    /// Energy its threads spent on the CPU, in nanojoules.
    pub energy_nj: u64,
    /// Energy billed to it for work other processes did on its behalf, in
    /// nanojoules.
    pub billed_nj: u64,
    /// User and system CPU time, in nanoseconds.
    pub cpu_ns: u64,
    /// Times an interrupt woke one of its threads.
    pub interrupt_wakeups: u64,
    /// Of those, times it woke the whole chip out of idle, the costly kind.
    pub idle_wakeups: u64,
}

impl Counters {
    /// What grew from `earlier` to `self`. A counter that went down, which only
    /// happens when a process ID was reused, counts as zero.
    #[must_use]
    pub fn since(self, earlier: Counters) -> Counters {
        Counters {
            energy_nj: self.energy_nj.saturating_sub(earlier.energy_nj),
            billed_nj: self.billed_nj.saturating_sub(earlier.billed_nj),
            cpu_ns: self.cpu_ns.saturating_sub(earlier.cpu_ns),
            interrupt_wakeups: self
                .interrupt_wakeups
                .saturating_sub(earlier.interrupt_wakeups),
            idle_wakeups: self.idle_wakeups.saturating_sub(earlier.idle_wakeups),
        }
    }

    /// Both added up.
    #[must_use]
    pub fn plus(self, other: Counters) -> Counters {
        Counters {
            energy_nj: self.energy_nj.saturating_add(other.energy_nj),
            billed_nj: self.billed_nj.saturating_add(other.billed_nj),
            cpu_ns: self.cpu_ns.saturating_add(other.cpu_ns),
            interrupt_wakeups: self
                .interrupt_wakeups
                .saturating_add(other.interrupt_wakeups),
            idle_wakeups: self.idle_wakeups.saturating_add(other.idle_wakeups),
        }
    }
}

/// One process in a snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProcessCounters {
    /// Process ID.
    pub pid: i32,
    /// Executable file name.
    pub name: String,
    /// What it does.
    pub role: Role,
    /// Which utility it is, such as `network` or `audio`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    /// Its counters at the time of the snapshot.
    pub counters: Counters,
}

impl ProcessCounters {
    /// Whether `other` is the same process: the same ID under the same name.
    #[must_use]
    pub fn same_process(&self, other: &ProcessCounters) -> bool {
        self.pid == other.pid && self.name == other.name
    }

    /// The role with its service, such as `utility network`, for tables.
    #[must_use]
    pub fn label(&self) -> String {
        match &self.service {
            Some(service) => format!("{} {service}", self.role.label()),
            None => self.role.label().to_owned(),
        }
    }
}

/// The counters of every process in one tree at one moment. The root comes first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    /// Root process ID.
    pub root: i32,
    /// Root executable name.
    pub name: String,
    /// Every process that could be read.
    pub processes: Vec<ProcessCounters>,
}

impl Snapshot {
    /// Reads each process of a tree [`tandem_memory`] found, with `read`. A
    /// process `read` cannot read has exited and is left out.
    pub fn of_tree(tree: &MemoryReport, mut read: impl FnMut(i32) -> Option<Counters>) -> Snapshot {
        Snapshot {
            root: tree.root,
            name: tree.name.clone(),
            processes: tree
                .processes
                .iter()
                .filter_map(|p| {
                    Some(ProcessCounters {
                        pid: p.pid,
                        name: p.name.clone(),
                        role: p.role,
                        service: p.service.clone(),
                        counters: read(p.pid)?,
                    })
                })
                .collect(),
        }
    }

    /// Each process of `self` with what it counted since `earlier`. A process
    /// missing from `earlier` started since, so all it counted is new. A process
    /// that exited since `earlier` is not in `self`, and its last moments are lost.
    #[must_use]
    pub fn since(&self, earlier: &Snapshot) -> Vec<ProcessCounters> {
        self.processes
            .iter()
            .map(|p| {
                let before = earlier
                    .processes
                    .iter()
                    .find(|e| e.same_process(p))
                    .map_or(Counters::default(), |e| e.counters);
                ProcessCounters {
                    counters: p.counters.since(before),
                    ..p.clone()
                }
            })
            .collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn process(pid: i32, role: Role, energy_nj: u64, cpu_ns: u64) -> ProcessCounters {
        ProcessCounters {
            pid,
            name: format!("p{pid}"),
            role,
            service: None,
            counters: Counters {
                energy_nj,
                billed_nj: 0,
                cpu_ns,
                interrupt_wakeups: energy_nj / 10,
                idle_wakeups: energy_nj / 100,
            },
        }
    }

    pub(crate) fn snapshot(processes: Vec<ProcessCounters>) -> Snapshot {
        Snapshot {
            root: 1,
            name: "b".into(),
            processes,
        }
    }

    #[test]
    fn a_counter_that_went_down_counts_as_zero() {
        let a = Counters {
            energy_nj: 10,
            cpu_ns: 5,
            ..Counters::default()
        };
        let b = Counters {
            energy_nj: 4,
            cpu_ns: 9,
            ..Counters::default()
        };
        assert_eq!(b.since(a).energy_nj, 0);
        assert_eq!(b.since(a).cpu_ns, 4);
        assert_eq!(a.plus(b).energy_nj, 14);
    }

    #[test]
    fn a_new_process_counts_in_full_and_a_reused_pid_starts_over() {
        let earlier = snapshot(vec![
            process(1, Role::Browser, 100, 10),
            process(2, Role::Renderer, 50, 5),
        ]);
        let mut reused = process(2, Role::Renderer, 30, 3);
        reused.name = "other".into();
        let later = snapshot(vec![
            process(1, Role::Browser, 160, 16),
            reused,
            process(3, Role::Gpu, 20, 2),
        ]);
        let grew: Vec<u64> = later
            .since(&earlier)
            .iter()
            .map(|p| p.counters.energy_nj)
            .collect();
        assert_eq!(grew, [60, 30, 20]);
    }

    #[test]
    fn a_utility_is_labelled_with_its_service() {
        let mut p = process(4, Role::Utility, 0, 0);
        assert_eq!(p.label(), "utility");
        p.service = Some("network".into());
        assert_eq!(p.label(), "utility network");
    }
}
