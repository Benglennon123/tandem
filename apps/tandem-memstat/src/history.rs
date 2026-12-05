//! `--history`: reads the samples kept in a history folder and prints a summary.
//! Also lends `--processes` the sites the newest sample saw.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;

use anyhow::{Context as _, bail};
use tandem_memory::{MemoryReport, history};

use crate::Args;

/// How old a sample may be to lend its sites to a measurement now. The shell
/// samples once a minute.
const FRESH: u64 = 150;

fn dir(args: &Args) -> PathBuf {
    args.dir
        .clone()
        .unwrap_or_else(|| history::dir_in(&tandem_core::paths::default_profile_dir()))
}

/// The sites of the processes in the newest recent sample of `report`'s tree, by
/// process ID. Empty when the tree keeps no history in the folder.
pub(crate) fn sites(args: &Args, report: &MemoryReport) -> BTreeMap<i32, String> {
    let since = history::now().saturating_sub(FRESH);
    let samples = history::read(&dir(args), since).unwrap_or_default();
    let Some(newest) = samples.iter().rev().find(|s| s.pid == report.root) else {
        return BTreeMap::new();
    };
    newest
        .top
        .iter()
        .map(|p| (p.pid, p.hosts()))
        .filter(|(_, hosts)| !hosts.is_empty())
        .collect()
}

/// Prints the summary of the samples in the last `--since` hours.
pub(crate) fn print(args: &Args) -> anyhow::Result<()> {
    let dir = dir(args);
    let now = history::now();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Hours, clamped.
    let back = (args.since.max(0.0) * 3600.0) as u64;
    let samples = history::read(&dir, now.saturating_sub(back))
        .with_context(|| format!("reading {}", dir.display()))?;
    let samples: Vec<_> = samples
        .into_iter()
        .filter(|s| args.apps.is_empty() || args.apps.contains(&s.app))
        .collect();
    if samples.is_empty() {
        bail!(
            "no memory samples in {} from the last {} hours. tandem keeps one a minute while it runs",
            dir.display(),
            args.since
        );
    }
    let mut out = std::io::stdout().lock();
    if args.json {
        serde_json::to_writer_pretty(&mut out, &samples).context("writing json")?;
        writeln!(out)?;
    } else {
        let since = samples.first().map_or(0, |s| s.at);
        let notes = history::read_notes(&dir, since).unwrap_or_default();
        write!(out, "{}", history::summary::summary(&samples, &notes, now))?;
    }
    Ok(())
}
