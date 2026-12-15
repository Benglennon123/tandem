//! Memory through time: one line of JSON per sample, one file per day.
//!
//! The shell appends a sample every minute while it runs, and `just mem --record`
//! does the same for any browser. `just mem-history` reads them back and sums them
//! up with [`summary`]. Files live in a folder of the profile, named by UTC day,
//! and are kept for [`KEEP_DAYS`]. A sample holds sizes, roles and the sites each
//! large renderer hosts, as registrable domains such as `github.com`. Never a URL,
//! path or title.

pub(crate) mod floor;
pub(crate) mod sites;
pub mod summary;
pub(crate) mod tabs;

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::feel::Note;
use crate::format::whole_megabytes;
use crate::report::{MemoryReport, Role};
use crate::system::System;

pub use sites::{Hosted, Sites, set_site_source};
pub use tabs::{Tabs, note_switch, note_tabs};

/// Days of samples kept. Older files are deleted when a new day's file starts.
pub const KEEP_DAYS: u64 = 30;

/// How many of the largest processes each sample keeps.
const TOP: usize = 12;

const DAY: u64 = tandem_core::utc_day::DAY_SECS;

/// One measurement of one browser's tree, as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sample {
    /// When, in seconds since the Unix epoch.
    pub at: u64,
    /// The root executable, such as `tandem-shell` or `Google Chrome`.
    pub app: String,
    /// The root process ID. A new ID means a new session.
    pub pid: i32,
    /// The whole tree's footprint in megabytes.
    pub total_mb: u64,
    /// Each role present, with its footprint and process count.
    pub roles: BTreeMap<Role, RoleMb>,
    /// Open tabs and loaded pages, when the browser itself took the sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tabs: Option<Tabs>,
    /// The whole Mac's memory, when the browser itself took the sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<System>,
    /// The largest processes, largest first.
    pub top: Vec<TopProcess>,
}

/// One role's share of a sample.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleMb {
    /// Footprint in megabytes.
    pub mb: u64,
    /// Processes with this role.
    pub count: usize,
}

/// One of the largest processes in a sample.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopProcess {
    /// Process ID, so one process can be followed through time.
    pub pid: i32,
    /// What it does.
    pub role: Role,
    /// Which utility it is, such as `network`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    /// Footprint now, in megabytes.
    pub mb: u64,
    /// The highest footprint over its life, in megabytes.
    pub peak_mb: u64,
    /// For a renderer, the sites of the tab pages it runs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sites: Vec<String>,
    /// For a renderer, sites it runs only in frames inside other sites' pages.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<String>,
}

impl TopProcess {
    /// What it hosts, such as `github.com` or `frames youtube.com`. Empty if unknown.
    pub fn hosts(&self) -> String {
        hosts(&self.sites, &self.frames)
    }
}

/// `pages` joined, or `frames ` and the frame sites when it runs no pages.
pub fn hosts(pages: &[String], frames: &[String]) -> String {
    if pages.is_empty() && !frames.is_empty() {
        format!("frames {}", frames.join(", "))
    } else {
        pages.join(", ")
    }
}

impl Sample {
    /// The sample for `report`, taken at `at` seconds since the epoch, with the
    /// sites each renderer hosts.
    pub fn new(report: &MemoryReport, at: u64, tabs: Option<Tabs>, sites: &Sites) -> Sample {
        let roles = report
            .by_role()
            .into_iter()
            .map(|r| {
                let mb = whole_megabytes(r.footprint);
                (r.role, RoleMb { mb, count: r.count })
            })
            .collect();
        let mut processes: Vec<_> = report.processes.iter().collect();
        processes.sort_by_key(|p| std::cmp::Reverse(p.usage.footprint));
        let top = processes
            .into_iter()
            .take(TOP)
            .map(|p| {
                let hosted = sites.get(&p.pid).cloned().unwrap_or_default();
                TopProcess {
                    pid: p.pid,
                    role: p.role,
                    service: p.service.clone(),
                    mb: whole_megabytes(p.usage.footprint),
                    peak_mb: whole_megabytes(p.usage.peak),
                    sites: hosted.pages,
                    frames: hosted.frames,
                }
            })
            .collect();
        Sample {
            at,
            app: report.name.clone(),
            pid: report.root,
            total_mb: whole_megabytes(report.total()),
            roles,
            tabs,
            system: None,
            top,
        }
    }

    /// One role's share, zero if the role is absent.
    pub fn role(&self, role: Role) -> RoleMb {
        self.roles.get(&role).copied().unwrap_or_default()
    }
}

/// Seconds since the Unix epoch.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The folder of day files in a profile.
pub fn dir_in(profile: &Path) -> PathBuf {
    profile.join("memory")
}

/// Appends `sample` to its day's file in `dir`. Starting a new day's file deletes
/// files older than [`KEEP_DAYS`].
pub fn append(dir: &Path, sample: &Sample) -> std::io::Result<()> {
    append_line(dir, sample.at, sample)
}

/// Appends a [`Note`] to its day's file in `dir`, next to the samples. Readers of
/// samples skip it, since it does not parse as one.
pub fn append_note(dir: &Path, note: &Note) -> std::io::Result<()> {
    append_line(dir, note.at(), note)
}

fn append_line(dir: &Path, at: u64, value: &impl Serialize) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(file_name(at / DAY));
    if !path.exists() {
        prune(dir, at / DAY)?;
    }
    let mut line = serde_json::to_vec(value).map_err(std::io::Error::other)?;
    line.push(b'\n');
    // One write per line, so a reader never sees half of one.
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(&line)
}

/// Every sample in `dir` taken at or after `since`, oldest first. Lines that do not
/// parse, such as one cut short by a crash, are skipped.
pub fn read(dir: &Path, since: u64) -> std::io::Result<Vec<Sample>> {
    let mut samples: Vec<Sample> = read_lines(dir, since, |s: &Sample| s.at)?;
    samples.sort_by_key(|s| s.at);
    Ok(samples)
}

/// Every [`Note`] in `dir` from `since` on, oldest first.
pub fn read_notes(dir: &Path, since: u64) -> std::io::Result<Vec<Note>> {
    let mut notes: Vec<Note> = read_lines(dir, since, Note::at)?;
    notes.sort_by_key(Note::at);
    Ok(notes)
}

/// Every line in the day files from `since` on that parses as a `T` at or after
/// `since`, by `at`.
fn read_lines<T: serde::de::DeserializeOwned>(
    dir: &Path,
    since: u64,
    at: impl Fn(&T) -> u64,
) -> std::io::Result<Vec<T>> {
    let first = file_name(since / DAY);
    let mut names: Vec<String> = day_files(dir)?
        .into_iter()
        .filter(|name| *name >= first)
        .collect();
    names.sort();
    let mut values = Vec::new();
    for name in names {
        let file = BufReader::new(File::open(dir.join(name))?);
        for line in file.lines() {
            if let Ok(value) = serde_json::from_str::<T>(&line?)
                && at(&value) >= since
            {
                values.push(value);
            }
        }
    }
    Ok(values)
}

fn prune(dir: &Path, today: u64) -> std::io::Result<()> {
    let oldest = file_name(today.saturating_sub(KEEP_DAYS - 1));
    for name in day_files(dir)? {
        if name < oldest {
            std::fs::remove_file(dir.join(name))?;
        }
    }
    Ok(())
}

fn day_files(dir: &Path) -> std::io::Result<Vec<String>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut names = Vec::new();
    for entry in entries {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if tandem_core::utc_day::is_file_name(&name) {
            names.push(name);
        }
    }
    Ok(names)
}

fn file_name(day: u64) -> String {
    tandem_core::utc_day::file_name(day)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::report::{ProcessSample, Usage};

    pub(crate) fn report(pid: i32, sizes: &[(Role, u64)]) -> MemoryReport {
        let processes = sizes
            .iter()
            .enumerate()
            .map(|(i, &(role, mb))| ProcessSample {
                pid: pid + i32::try_from(i).unwrap_or(0),
                parent: pid,
                name: "tandem-shell".to_owned(),
                role,
                service: None,
                usage: Usage {
                    footprint: mb << 20,
                    peak: (mb * 2) << 20,
                },
            })
            .collect();
        MemoryReport {
            root: pid,
            name: "tandem-shell".to_owned(),
            processes,
        }
    }

    #[test]
    fn a_sample_keeps_roles_and_the_largest_processes() {
        let sizes = [
            (Role::Browser, 200),
            (Role::Renderer, 50),
            (Role::Renderer, 300),
            (Role::Gpu, 150),
            (Role::Utility, 10),
            (Role::Utility, 12),
        ];
        let hosted = Hosted {
            pages: vec!["github.com".to_owned()],
            frames: vec!["youtube.com".to_owned()],
        };
        let sites = Sites::from([(12, hosted), (11, Hosted::default())]);
        let sample = Sample::new(&report(10, &sizes), 5, None, &sites);
        assert_eq!(sample.total_mb, 722);
        assert_eq!(sample.role(Role::Renderer), RoleMb { mb: 350, count: 2 });
        assert_eq!(sample.role(Role::Plugin), RoleMb::default());
        let top: Vec<u64> = sample.top.iter().map(|p| p.mb).collect();
        assert_eq!(top, [300, 200, 150, 50, 12, 10]);
        assert_eq!(sample.top[0].peak_mb, 600);
        assert_eq!(sample.top[0].hosts(), "github.com");
        assert_eq!(sample.top[0].frames, ["youtube.com"]);
        assert_eq!(sample.top[1].hosts(), "");
        assert_eq!(
            hosts(&[], &["ads.example".to_owned()]),
            "frames ads.example"
        );
    }

    #[test]
    fn samples_round_trip_and_old_days_are_pruned() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let report = report(10, &[(Role::Browser, 100)]);
        let old = Sample::new(&report, 0, None, &Sites::new());
        let tabs = Some(Tabs {
            open: 3,
            views: 2,
            switches: 7,
        });
        let today = 40 * DAY;
        let recent = Sample::new(&report, today - DAY, tabs, &Sites::new());
        let now = Sample::new(&report, today + 60, tabs, &Sites::new());
        append(dir.path(), &old)?;
        append(dir.path(), &recent)?;
        std::fs::write(dir.path().join("notes.txt"), "kept")?;
        // A torn last line is skipped, not an error.
        let torn = dir.path().join(file_name(today / DAY - 1));
        let mut file = OpenOptions::new().append(true).open(torn)?;
        file.write_all(b"{\"at\":")?;
        append(dir.path(), &now)?;
        let note = Note::Step {
            at: today + 30,
            pid: 10,
            cached: false,
            commit_ms: 100,
            done_ms: 400,
        };
        append_note(dir.path(), &note)?;

        assert_eq!(read(dir.path(), 0)?, [recent.clone(), now.clone()]);
        assert_eq!(read(dir.path(), today)?, [now]);
        // Notes share the day files, and each reader sees only its own lines.
        assert_eq!(read_notes(dir.path(), 0)?, [note]);
        assert!(dir.path().join("notes.txt").exists());
        Ok(())
    }
}
