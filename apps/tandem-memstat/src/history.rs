//! `--history`: reads the samples kept in a history folder and prints a summary.

use std::io::Write as _;

use anyhow::{Context as _, bail};
use tandem_memory::history;

use crate::Args;

/// Prints the summary of the samples in the last `--since` hours.
pub(crate) fn print(args: &Args) -> anyhow::Result<()> {
    let dir = args
        .dir
        .clone()
        .unwrap_or_else(|| history::dir_in(&tandem_core::paths::default_profile_dir()));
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
        write!(out, "{}", history::summary::summary(&samples, now))?;
    }
    Ok(())
}
