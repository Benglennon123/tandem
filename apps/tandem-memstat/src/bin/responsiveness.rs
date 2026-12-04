//! `tandem-responsiveness`: sums up the responsiveness tandem kept in its profile.
//!
//! tandem appends what it measured to `<profile>/responsiveness/`, a file per day.
//! This reads the files and prints the headline, input lag and chrome actions by
//! percentile, hangs, and page INP by site. Read only. See docs/performance.md,
//! Responsiveness.

use std::path::PathBuf;

use anyhow::Context as _;
use clap::Parser;
use tandem_responsiveness::{daily, recorder, report};

#[derive(Debug, Parser)]
#[command(about = "Sum up how responsive tandem was")]
struct Args {
    /// Hours to look back.
    #[arg(long, default_value_t = 24)]
    since: u64,
    /// The responsiveness folder. Defaults to the everyday profile's.
    #[arg(long)]
    dir: Option<PathBuf>,
    /// Print the summary as JSON.
    #[arg(long)]
    json: bool,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let dir = args
        .dir
        .unwrap_or_else(|| daily::dir_in(&tandem_core::paths::default_profile_dir()));
    let since = recorder::now_secs().saturating_sub(args.since * 3600);
    let tallies = daily::read(&dir, since).with_context(|| format!("reading {}", dir.display()))?;
    let summary = report::summarize(&tallies);
    let text = if args.json {
        serde_json::to_string_pretty(&summary)? + "\n"
    } else {
        format!(
            "{} in the last {} hours\n\n{}",
            dir.display(),
            args.since,
            summary.render()
        )
    };
    std::io::Write::write_all(&mut std::io::stdout(), text.as_bytes())?;
    Ok(())
}
