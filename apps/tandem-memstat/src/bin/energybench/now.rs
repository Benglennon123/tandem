//! `--now`: reads every running tandem, or another browser, for a while and
//! prints its energy by role and its busiest processes. Only reads, so it is
//! safe next to the human's tandem.

use std::io::Write as _;
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use tandem_energy::{Snapshot, Window};

/// How often `--now` reads the counters, so helpers that exit lose little.
const EVERY: Duration = Duration::from_secs(2);

/// Reads every tree whose root is named `app` for `secs` and prints each.
pub(crate) fn print(app: &str, secs: u64, top: usize) -> anyhow::Result<()> {
    let mut out = std::io::stdout().lock();
    let first = tandem_energy::snapshot_named(&[app]).context("reading")?;
    if first.is_empty() {
        bail!("no {app} is running");
    }
    let mut trees: Vec<(Snapshot, Window)> =
        first.into_iter().map(|s| (s, Window::default())).collect();
    writeln!(out, "Reading {} {app} for {secs} s.", trees.len())?;
    let end = Instant::now() + Duration::from_secs(secs);
    let mut last = Instant::now();
    while Instant::now() < end {
        std::thread::sleep(EVERY.min(end.saturating_duration_since(Instant::now())));
        let now = Instant::now();
        let secs = now.duration_since(last).as_secs_f64();
        last = now;
        for (before, window) in &mut trees {
            if let Ok(after) = tandem_energy::snapshot(before.root) {
                window.add(before, &after, secs);
                *before = after;
            }
        }
    }
    for (snapshot, window) in &trees {
        writeln!(out, "\n{}  pid {}", snapshot.name, snapshot.root)?;
        write!(out, "{}", tandem_energy::format::table(window, top))?;
    }
    Ok(())
}
