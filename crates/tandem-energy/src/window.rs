//! Rates over a stretch of time: what a tree used between snapshots, added up by
//! role and by process, divided by the time. Plain data with tests.
//!
//! A window is built from consecutive snapshots. Adding each pair, rather than
//! only the first and the last, keeps what a process used before it exited.

use std::collections::BTreeMap;

use serde::Serialize;
use tandem_memory::Role;

use crate::counters::{Counters, ProcessCounters, Snapshot};

/// Use per unit of time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Rate {
    /// Average CPU power, in milliwatts. A milliwatt for a minute is 0.06 J.
    pub milliwatts: f64,
    /// CPU time as a share of one core, in percent. Four busy cores read 400.
    pub cpu_percent: f64,
    /// Interrupt wakeups per second.
    pub wakeups_per_sec: f64,
    /// Wakeups per second that took the whole chip out of idle.
    pub idle_wakeups_per_sec: f64,
    /// Energy billed for work others did on its behalf, in milliwatts.
    pub billed_milliwatts: f64,
}

#[allow(clippy::cast_precision_loss)] // Counters stay far below 2^52 in a window.
impl Rate {
    /// The rate of `used` over `secs`. Zero for no time.
    #[must_use]
    pub fn of(used: Counters, secs: f64) -> Rate {
        if secs <= 0.0 {
            return Rate::default();
        }
        Rate {
            milliwatts: used.energy_nj as f64 / 1e6 / secs,
            cpu_percent: used.cpu_ns as f64 / 1e7 / secs,
            wakeups_per_sec: used.interrupt_wakeups as f64 / secs,
            idle_wakeups_per_sec: used.idle_wakeups as f64 / secs,
            billed_milliwatts: used.billed_nj as f64 / 1e6 / secs,
        }
    }

    /// Energy per minute, in joules.
    #[must_use]
    pub fn joules_per_minute(&self) -> f64 {
        self.milliwatts * 60.0 / 1000.0
    }
}

/// One role's use over a window.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct RoleRate {
    /// The role.
    pub role: Role,
    /// How many of its processes ran at the last snapshot.
    pub count: usize,
    /// Its rate.
    #[serde(flatten)]
    pub rate: Rate,
}

/// One process's use over a window.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProcessRate {
    /// Process ID.
    pub pid: i32,
    /// Its role with its service, such as `utility network`.
    pub label: String,
    /// Its rate.
    #[serde(flatten)]
    pub rate: Rate,
}

/// What a tree used over a stretch of time.
#[derive(Debug, Clone, Default)]
pub struct Window {
    secs: f64,
    roles: BTreeMap<Role, Counters>,
    counts: BTreeMap<Role, usize>,
    processes: Vec<ProcessCounters>,
}

impl Window {
    /// Adds what the tree used from `earlier` to `later`, `secs` apart.
    pub fn add(&mut self, earlier: &Snapshot, later: &Snapshot, secs: f64) {
        self.secs += secs.max(0.0);
        self.counts.clear();
        for p in later.since(earlier) {
            *self.counts.entry(p.role).or_default() += 1;
            let role = self.roles.entry(p.role).or_default();
            *role = role.plus(p.counters);
            match self.processes.iter_mut().find(|q| q.same_process(&p)) {
                Some(q) => q.counters = q.counters.plus(p.counters),
                None => self.processes.push(p),
            }
        }
    }

    /// The time the window covers, in seconds.
    #[must_use]
    pub fn secs(&self) -> f64 {
        self.secs
    }

    /// The whole tree's rate.
    #[must_use]
    pub fn total(&self) -> Rate {
        let used = self
            .roles
            .values()
            .fold(Counters::default(), |sum, c| sum.plus(*c));
        Rate::of(used, self.secs)
    }

    /// Each role that ran, in [`Role::ALL`] order.
    #[must_use]
    pub fn by_role(&self) -> Vec<RoleRate> {
        self.roles
            .iter()
            .map(|(&role, &used)| RoleRate {
                role,
                count: self.counts.get(&role).copied().unwrap_or(0),
                rate: Rate::of(used, self.secs),
            })
            .collect()
    }

    /// One role's rate, zero if none of its processes ran.
    #[must_use]
    pub fn role(&self, role: Role) -> Rate {
        Rate::of(
            self.roles.get(&role).copied().unwrap_or_default(),
            self.secs,
        )
    }

    /// The `n` processes that used the most energy, most first.
    #[must_use]
    pub fn top(&self, n: usize) -> Vec<ProcessRate> {
        let mut all: Vec<&ProcessCounters> = self.processes.iter().collect();
        all.sort_by_key(|p| std::cmp::Reverse(p.counters.energy_nj));
        all.into_iter()
            .take(n)
            .map(|p| ProcessRate {
                pid: p.pid,
                label: p.label(),
                rate: Rate::of(p.counters, self.secs),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::counters::tests::{process, snapshot};

    #[test]
    fn rates_divide_by_the_time() {
        let used = Counters {
            energy_nj: 3_000_000_000,
            billed_nj: 0,
            cpu_ns: 1_500_000_000,
            interrupt_wakeups: 300,
            idle_wakeups: 30,
        };
        let rate = Rate::of(used, 3.0);
        assert!((rate.milliwatts - 1000.0).abs() < 1e-9);
        assert!((rate.cpu_percent - 50.0).abs() < 1e-9);
        assert!((rate.wakeups_per_sec - 100.0).abs() < 1e-9);
        assert!((rate.idle_wakeups_per_sec - 10.0).abs() < 1e-9);
        assert!((rate.joules_per_minute() - 60.0).abs() < 1e-9);
        assert_eq!(Rate::of(used, 0.0), Rate::default());
    }

    #[test]
    fn a_window_adds_each_step_and_keeps_processes_that_exited() {
        let s0 = snapshot(vec![
            process(1, Role::Browser, 0, 0),
            process(2, Role::Renderer, 0, 0),
        ]);
        let s1 = snapshot(vec![
            process(1, Role::Browser, 1_000_000, 10),
            process(2, Role::Renderer, 4_000_000, 40),
        ]);
        // The renderer exits and another starts.
        let s2 = snapshot(vec![
            process(1, Role::Browser, 3_000_000, 30),
            process(3, Role::Renderer, 2_000_000, 20),
        ]);
        let mut w = Window::default();
        w.add(&s0, &s1, 1.0);
        w.add(&s1, &s2, 1.0);
        assert!((w.secs() - 2.0).abs() < 1e-9);
        // 3 mJ browser + 6 mJ renderers over 2 s.
        assert!((w.total().milliwatts - 4.5).abs() < 1e-9);
        assert!((w.role(Role::Renderer).milliwatts - 3.0).abs() < 1e-9);
        let roles = w.by_role();
        assert_eq!(roles[0].role, Role::Browser);
        assert_eq!(roles[1].count, 1);
        let top = w.top(2);
        assert_eq!(top[0].pid, 2);
        assert_eq!(top[1].pid, 1);
        assert_eq!(w.role(Role::Gpu), Rate::default());
    }
}
