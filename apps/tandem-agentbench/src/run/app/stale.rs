//! Bench apps and run folders left behind by a runner that is gone.
//!
//! Each run folder holds `runner.pid`, the runner that launched it. A folder or app is
//! stale when that runner is no longer running. Folders from before `runner.pid` have
//! no owner: their app counts as stale only while no other runner is running, and an
//! empty folder once it is older than any launch takes. Apps are found by their bench
//! socket only, so the human's tandem is never listed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::procs::{self, BenchApp};

/// How old an ownerless folder with no app must be to count as left behind.
const ORPHAN_AFTER: Duration = Duration::from_secs(120);

/// Who owns a run folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// The runner named in `runner.pid` is still running.
    Alive(u32),
    /// The runner named in `runner.pid` is gone.
    Gone(u32),
    /// No `runner.pid`, or no folder at all.
    Unknown,
}

/// One bench run found on the machine: its folder, its app, or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The run's ID.
    pub id: String,
    /// `/tmp/tandem-bench-<id>`, if it still exists.
    pub dir: Option<PathBuf>,
    /// Its app, if one is running.
    pub app: Option<u32>,
    /// The runner that launched it.
    pub owner: Owner,
    /// How long since the folder last changed.
    pub age: Option<Duration>,
}

impl Entry {
    /// Whether this run was left behind. `others` says whether another runner is
    /// running, which decides for runs with no recorded owner.
    pub fn stale(&self, others: bool) -> bool {
        match self.owner {
            Owner::Alive(_) => false,
            Owner::Gone(_) => true,
            Owner::Unknown if self.app.is_some() => !others,
            Owner::Unknown => self.age.is_some_and(|age| age > ORPHAN_AFTER),
        }
    }
}

/// The runner PID in a `runner.pid` file.
pub fn parse_owner(text: &str) -> Option<u32> {
    text.trim().parse().ok()
}

/// Every bench run under `root`, joined with the running `apps` by ID. `alive` says
/// whether a runner PID is still running.
pub fn collect(
    root: &Path,
    apps: &[BenchApp],
    alive: impl Fn(u32) -> bool,
    now: SystemTime,
) -> Vec<Entry> {
    let mut runs: BTreeMap<String, Entry> = BTreeMap::new();
    let found = std::fs::read_dir(root).into_iter().flatten().flatten();
    for item in found {
        let name = item.file_name();
        let Some(id) = name.to_str().and_then(procs::dir_id) else {
            continue;
        };
        let dir = item.path();
        let owner = std::fs::read_to_string(dir.join(procs::OWNER_FILE))
            .ok()
            .and_then(|t| parse_owner(&t))
            .map_or(Owner::Unknown, |pid| {
                if alive(pid) {
                    Owner::Alive(pid)
                } else {
                    Owner::Gone(pid)
                }
            });
        let age = item
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok());
        runs.insert(
            id.to_owned(),
            Entry {
                id: id.to_owned(),
                dir: Some(dir),
                app: None,
                owner,
                age,
            },
        );
    }
    for app in apps {
        runs.entry(app.id.clone())
            .or_insert_with(|| Entry {
                id: app.id.clone(),
                dir: None,
                app: None,
                owner: Owner::Unknown,
                age: None,
            })
            .app = Some(app.pid);
    }
    runs.into_values().collect()
}

/// The stale runs on this machine now.
pub fn scan() -> Vec<Entry> {
    let others = !procs::other_runners().is_empty();
    let apps = procs::bench_apps();
    collect(
        Path::new("/tmp"),
        &apps,
        procs::runner_alive,
        SystemTime::now(),
    )
    .into_iter()
    .filter(|e| e.stale(others))
    .collect()
}

/// Logs each stale run, with how to clean them.
pub fn report(stale: &[Entry]) {
    for e in stale {
        tracing::warn!(
            id = %e.id, app = ?e.app, owner = ?e.owner,
            dir = ?e.dir.as_ref().map(|d| d.display().to_string()),
            "stale bench run left behind"
        );
    }
    if !stale.is_empty() {
        tracing::warn!(
            count = stale.len(),
            "run tandem-agentbench --clean-stale to quit and remove them"
        );
    }
}

/// Quits each stale run's app with SIGTERM and removes its folder. Returns how many
/// runs were cleaned.
pub fn clean(stale: &[Entry]) -> usize {
    let apps = procs::bench_apps();
    for e in stale {
        // Look again just before signalling, so a PID is only ever one of ours.
        let pid = e
            .app
            .filter(|pid| apps.iter().any(|a| a.pid == *pid && a.id == e.id));
        let clean = pid.is_none_or(procs::stop);
        let removed = e
            .dir
            .as_ref()
            .is_none_or(|d| std::fs::remove_dir_all(d).is_ok());
        tracing::info!(id = %e.id, pid, clean, removed, "cleaned a stale bench run");
    }
    stale.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(owner: Owner, app: Option<u32>, age: u64) -> Entry {
        Entry {
            id: "5adc6e7c".to_owned(),
            dir: Some(PathBuf::from("/tmp/tandem-bench-5adc6e7c")),
            app,
            owner,
            age: Some(Duration::from_secs(age)),
        }
    }

    #[test]
    fn a_live_runner_keeps_its_run() {
        assert!(!entry(Owner::Alive(7), Some(9), 9999).stale(false));
        assert!(!entry(Owner::Alive(7), None, 9999).stale(true));
    }

    #[test]
    fn a_gone_runner_leaves_its_run_stale() {
        assert!(entry(Owner::Gone(7), Some(9), 0).stale(true));
        assert!(entry(Owner::Gone(7), None, 0).stale(true));
    }

    #[test]
    fn an_ownerless_app_is_stale_only_with_no_other_runner() {
        assert!(entry(Owner::Unknown, Some(9), 0).stale(false));
        assert!(!entry(Owner::Unknown, Some(9), 0).stale(true));
    }

    #[test]
    fn an_ownerless_empty_folder_is_stale_once_old() {
        assert!(!entry(Owner::Unknown, None, 5).stale(false));
        assert!(entry(Owner::Unknown, None, 600).stale(true));
    }

    #[test]
    fn owner_files_parse() {
        assert_eq!(parse_owner("4242\n"), Some(4242));
        assert_eq!(parse_owner("x"), None);
    }

    #[test]
    fn folders_and_apps_join_by_run_id() {
        let root = tempfile::tempdir().unwrap();
        let mk = |id: &str, owner: Option<&str>| {
            let dir = root.path().join(format!("tandem-bench-{id}"));
            std::fs::create_dir(&dir).unwrap();
            if let Some(o) = owner {
                std::fs::write(dir.join(procs::OWNER_FILE), o).unwrap();
            }
        };
        mk("aaaaaaaa", Some("1"));
        mk("bbbbbbbb", Some("2"));
        mk("cccccccc", None);
        std::fs::create_dir(root.path().join("tandem-bench-nothex!")).unwrap();
        std::fs::create_dir(root.path().join("other")).unwrap();
        let apps = [
            BenchApp {
                pid: 10,
                exe: "/a/Contents/MacOS/tandem-shell".to_owned(),
                id: "aaaaaaaa".to_owned(),
            },
            BenchApp {
                pid: 11,
                exe: "/a/Contents/MacOS/tandem-shell".to_owned(),
                id: "dddddddd".to_owned(),
            },
        ];
        let runs = collect(root.path(), &apps, |pid| pid == 2, SystemTime::now());
        let ids: Vec<_> = runs.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["aaaaaaaa", "bbbbbbbb", "cccccccc", "dddddddd"]);
        assert_eq!((runs[0].owner, runs[0].app), (Owner::Gone(1), Some(10)));
        assert_eq!((runs[1].owner, runs[1].app), (Owner::Alive(2), None));
        assert_eq!(runs[2].owner, Owner::Unknown);
        assert_eq!((runs[3].dir.clone(), runs[3].app), (None, Some(11)));
        let stale: Vec<_> = runs
            .iter()
            .filter(|e| e.stale(true))
            .map(|e| &e.id)
            .collect();
        assert_eq!(stale, ["aaaaaaaa"]);
    }
}
