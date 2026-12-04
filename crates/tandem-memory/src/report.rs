//! Plain data for one measurement: which processes form a tree, their roles and
//! their memory. No OS calls, so it is tested anywhere.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

/// What a process does in a browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// The root: the chrome and the broker in tandem.
    Browser,
    /// A Chromium renderer. Roughly one per site in open tabs.
    Renderer,
    /// Chromium's GPU process.
    Gpu,
    /// Chromium utility processes: network, storage, audio and others.
    Utility,
    /// Chromium plugin and notification helpers.
    Plugin,
    /// Anything else, such as a crash handler, or a browser that is not Chromium.
    Other,
}

impl Role {
    /// Every role, in report order.
    pub const ALL: [Role; 6] = [
        Role::Browser,
        Role::Renderer,
        Role::Gpu,
        Role::Utility,
        Role::Plugin,
        Role::Other,
    ];

    /// The role of a process below the root. Chromium's `--type=` argument decides
    /// it when present, since the GPU and utility processes share one executable.
    /// Otherwise the executable name does: `<App> Helper (Renderer)` and so on.
    pub fn of_child(name: &str, args: &[String]) -> Role {
        match flag(args, "--type=") {
            Some("renderer") => Role::Renderer,
            Some("gpu-process") => Role::Gpu,
            Some("utility") => Role::Utility,
            Some("ppapi" | "plugin") => Role::Plugin,
            Some(_) => Role::Other,
            None => Role::of_name(name),
        }
    }

    fn of_name(name: &str) -> Role {
        if name.ends_with("Helper (Renderer)") {
            Role::Renderer
        } else if name.ends_with("Helper (GPU)") {
            Role::Gpu
        } else if name.ends_with("Helper (Plugin)") || name.ends_with("Helper (Alerts)") {
            Role::Plugin
        } else if name.ends_with("Helper") {
            Role::Utility
        } else {
            Role::Other
        }
    }

    /// Lowercase label for tables and logs.
    pub fn label(self) -> &'static str {
        match self {
            Role::Browser => "browser",
            Role::Renderer => "renderer",
            Role::Gpu => "gpu",
            Role::Utility => "utility",
            Role::Plugin => "plugin",
            Role::Other => "other",
        }
    }
}

/// A running process, before its memory is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessInfo {
    /// Process ID.
    pub pid: i32,
    /// Parent process ID.
    pub parent: i32,
    /// Executable file name, such as `tandem-shell Helper (Renderer)`.
    pub name: String,
}

/// Memory one process uses, in bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Usage {
    /// Physical footprint now. Activity Monitor's Memory column.
    pub footprint: u64,
    /// The highest footprint over the process's life.
    pub peak: u64,
}

/// What reading one process gives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Measured {
    /// Its memory.
    pub usage: Usage,
    /// Its command line arguments, without the executable. Empty if unreadable.
    pub args: Vec<String>,
}

/// One process in a report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProcessSample {
    /// Process ID.
    pub pid: i32,
    /// Parent process ID.
    pub parent: i32,
    /// Executable file name.
    pub name: String,
    /// What it does.
    pub role: Role,
    /// Which utility it is, such as `network`, `storage` or `audio`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    /// Its memory.
    #[serde(flatten)]
    pub usage: Usage,
}

/// The processes of one role, added up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RoleTotal {
    /// The role.
    pub role: Role,
    /// How many processes have it.
    pub count: usize,
    /// Their footprints added up, in bytes.
    pub footprint: u64,
}

/// One measurement of a process tree. The root comes first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MemoryReport {
    /// Root process ID.
    pub root: i32,
    /// Root executable name.
    pub name: String,
    /// Every process in the tree that could be read, root first.
    pub processes: Vec<ProcessSample>,
}

impl MemoryReport {
    /// Builds the report for `root` and its descendants from a process list, reading
    /// each one with `read`. A process `read` cannot read is left out,
    /// since it has usually just exited. None if the root is missing or unreadable.
    pub fn build(
        root: i32,
        all: &[ProcessInfo],
        mut read: impl FnMut(i32) -> Option<Measured>,
    ) -> Option<MemoryReport> {
        let root_info = all.iter().find(|p| p.pid == root)?;
        let mut children: HashMap<i32, Vec<&ProcessInfo>> = HashMap::new();
        for p in all {
            if p.pid != p.parent {
                children.entry(p.parent).or_default().push(p);
            }
        }
        let mut processes = vec![ProcessSample {
            pid: root,
            parent: root_info.parent,
            name: root_info.name.clone(),
            role: Role::Browser,
            service: None,
            usage: read(root)?.usage,
        }];
        let mut seen = HashSet::from([root]);
        let mut queue = vec![root];
        while let Some(pid) = queue.pop() {
            for child in children.get(&pid).into_iter().flatten() {
                if !seen.insert(child.pid) {
                    continue;
                }
                queue.push(child.pid);
                if let Some(m) = read(child.pid) {
                    processes.push(ProcessSample {
                        pid: child.pid,
                        parent: child.parent,
                        name: child.name.clone(),
                        role: Role::of_child(&child.name, &m.args),
                        service: service(&m.args),
                        usage: m.usage,
                    });
                }
            }
        }
        processes[1..].sort_by_key(|p| (p.role, std::cmp::Reverse(p.usage.footprint)));
        Some(MemoryReport {
            root,
            name: root_info.name.clone(),
            processes,
        })
    }

    /// Every footprint in the tree added up, in bytes.
    pub fn total(&self) -> u64 {
        self.processes.iter().map(|p| p.usage.footprint).sum()
    }

    /// Totals for each role present, in [`Role::ALL`] order.
    pub fn by_role(&self) -> Vec<RoleTotal> {
        Role::ALL
            .iter()
            .filter_map(|&role| {
                let of_role = self.processes.iter().filter(|p| p.role == role);
                let (count, footprint) =
                    of_role.fold((0, 0), |(n, sum), p| (n + 1, sum + p.usage.footprint));
                (count > 0).then_some(RoleTotal {
                    role,
                    count,
                    footprint,
                })
            })
            .collect()
    }

    /// The total for one role, zero if none of its processes run.
    pub fn role(&self, role: Role) -> RoleTotal {
        self.by_role()
            .into_iter()
            .find(|t| t.role == role)
            .unwrap_or(RoleTotal {
                role,
                count: 0,
                footprint: 0,
            })
    }
}

/// The value of a `--name=value` argument.
fn flag<'a>(args: &'a [String], prefix: &str) -> Option<&'a str> {
    args.iter().find_map(|a| a.strip_prefix(prefix))
}

/// The utility's service from `--utility-sub-type=network.mojom.NetworkService`.
fn service(args: &[String]) -> Option<String> {
    let sub = flag(args, "--utility-sub-type=")?;
    Some(sub.split('.').next().unwrap_or(sub).to_owned())
}

/// The processes whose name `matches` and whose parent's name does not. Each is the
/// root of its own tree.
pub fn roots(all: &[ProcessInfo], matches: impl Fn(&str) -> bool) -> Vec<i32> {
    let names: HashMap<i32, &str> = all.iter().map(|p| (p.pid, p.name.as_str())).collect();
    let mut roots: Vec<i32> = all
        .iter()
        .filter(|p| matches(&p.name))
        .filter(|p| !names.get(&p.parent).is_some_and(|n| matches(n)))
        .map(|p| p.pid)
        .collect();
    roots.sort_unstable();
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: i32, parent: i32, name: &str) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent,
            name: name.to_owned(),
        }
    }

    fn mb(n: u64) -> Measured {
        Measured {
            usage: Usage {
                footprint: n << 20,
                peak: n << 20,
            },
            args: Vec::new(),
        }
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|&a| a.to_owned()).collect()
    }

    fn tree() -> Vec<ProcessInfo> {
        vec![
            proc(1, 0, "launchd"),
            proc(10, 1, "tandem-shell"),
            proc(11, 10, "tandem-shell Helper (GPU)"),
            proc(12, 10, "tandem-shell Helper"),
            proc(13, 10, "tandem-shell Helper (Renderer)"),
            proc(14, 10, "tandem-shell Helper (Renderer)"),
            proc(15, 12, "chrome_crashpad_handler"),
            proc(20, 1, "Google Chrome"),
            proc(21, 20, "Google Chrome Helper (Renderer)"),
        ]
    }

    #[test]
    fn roles_come_from_the_type_flag_then_the_name() {
        let helper = "tandem-shell Helper";
        let gpu = args(&["--type=gpu-process", "--gpu-recent-crash-count=0"]);
        assert_eq!(Role::of_child(helper, &gpu), Role::Gpu);
        assert_eq!(
            Role::of_child(helper, &args(&["--type=utility"])),
            Role::Utility
        );
        assert_eq!(
            Role::of_child(helper, &args(&["--type=zygote"])),
            Role::Other
        );
        assert_eq!(Role::of_child("Arc Helper (Renderer)", &[]), Role::Renderer);
        assert_eq!(Role::of_child("tandem-shell Helper (GPU)", &[]), Role::Gpu);
        assert_eq!(Role::of_child("Brave Browser Helper", &[]), Role::Utility);
        assert_eq!(
            Role::of_child("tandem-shell Helper (Alerts)", &[]),
            Role::Plugin
        );
        assert_eq!(Role::of_child("plugin-container", &[]), Role::Other);
    }

    #[test]
    fn utilities_name_their_service() -> Result<(), String> {
        let all = vec![proc(1, 0, "b"), proc(2, 1, "b Helper")];
        let report = MemoryReport::build(1, &all, |pid| {
            let mut m = mb(1);
            if pid == 2 {
                m.args = args(&[
                    "--type=utility",
                    "--utility-sub-type=network.mojom.NetworkService",
                ]);
            }
            Some(m)
        })
        .ok_or("no report")?;
        assert_eq!(report.processes[1].service.as_deref(), Some("network"));
        assert_eq!(report.processes[0].service, None);
        Ok(())
    }

    #[test]
    fn a_report_holds_the_root_and_every_descendant() -> Result<(), String> {
        let sizes = HashMap::from([(10, 200), (11, 80), (12, 20), (13, 150), (14, 90), (15, 5)]);
        let report = MemoryReport::build(10, &tree(), |pid| sizes.get(&pid).map(|&n| mb(n)))
            .ok_or("no report")?;
        let pids: Vec<i32> = report.processes.iter().map(|p| p.pid).collect();
        assert_eq!(pids, [10, 13, 14, 11, 12, 15]);
        assert_eq!(report.total(), 545 << 20);
        let renderer = report.role(Role::Renderer);
        assert_eq!((renderer.count, renderer.footprint), (2, 240 << 20));
        assert_eq!(report.role(Role::Plugin).count, 0);
        let roles: Vec<Role> = report.by_role().iter().map(|t| t.role).collect();
        assert_eq!(
            roles,
            [
                Role::Browser,
                Role::Renderer,
                Role::Gpu,
                Role::Utility,
                Role::Other
            ]
        );
        Ok(())
    }

    #[test]
    fn unreadable_children_are_skipped_but_an_unreadable_root_is_none() {
        let report = MemoryReport::build(10, &tree(), |pid| (pid != 13).then(|| mb(1)));
        assert_eq!(report.map(|r| r.processes.len()), Some(5));
        assert!(MemoryReport::build(10, &tree(), |pid| (pid != 10).then(|| mb(1))).is_none());
        assert!(MemoryReport::build(99, &tree(), |_| Some(mb(1))).is_none());
    }

    #[test]
    fn a_parent_loop_does_not_hang() {
        let all = vec![proc(1, 2, "a"), proc(2, 1, "b")];
        let report = MemoryReport::build(1, &all, |_| Some(mb(1)));
        assert_eq!(report.map(|r| r.processes.len()), Some(2));
    }

    #[test]
    fn roots_skip_matches_whose_parent_matches() {
        let mut all = tree();
        all.push(proc(30, 1, "tandem-shell"));
        all.push(proc(31, 30, "tandem-shell"));
        assert_eq!(roots(&all, |n| n == "tandem-shell"), [10, 30]);
        assert_eq!(roots(&all, |n| n == "Google Chrome"), [20]);
    }
}
