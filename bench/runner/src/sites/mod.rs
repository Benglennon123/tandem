//! The site compatibility suite: whether real sites work in tandem, before users say
//! they don't.
//!
//! Opens each site in `bench/sites/sites.toml`, logged out, in tandem on a background
//! app, once with blocking on and once off, and optionally in stock Chrome. A probe in
//! the page reads what showed, and the app's log adds console errors, blocked requests,
//! crashes and hangs. Each visit is judged works, degraded or broken, and blocking on is
//! compared with off to catch false positives. Needs the network. See
//! `docs/site-compat.md`.

pub mod chrome;
pub mod diff;
pub mod list;
pub mod logscan;
pub mod observe;
pub mod report;
pub mod tandem;
pub mod verdict;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::error::AgentbenchError;
use observe::{Mode, Observation};

/// The in-page probe, `bench/sites/probe.js`.
pub const PROBE: &str = include_str!("../../../sites/probe.js");

/// What a run does.
#[derive(Debug, Clone)]
pub struct Options {
    /// The tandem app bundle.
    pub app: PathBuf,
    /// The site list.
    pub sites: PathBuf,
    /// Only these sites. All when empty.
    pub only: Vec<String>,
    /// The browsers to run, in order.
    pub modes: Vec<Mode>,
    /// How long each page settles after it loads.
    pub settle: Duration,
    /// The Chrome app, for the baseline.
    pub chrome: PathBuf,
    /// Where results go.
    pub out: PathBuf,
    /// Judge these saved results again instead of visiting: results files, or the
    /// file one leg writes, merged.
    pub from: Vec<PathBuf>,
}

/// Runs the suite and writes `<out>/<time>.json` and `.md`. Returns the JSON's path
/// and the summary.
pub async fn run(opts: &Options) -> Result<(PathBuf, String), AgentbenchError> {
    let sites = list::load(&opts.sites)?;
    let sites = list::only(sites, &opts.only).map_err(AgentbenchError::Runner)?;
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let stamp = crate::run::results::utc_stamp(secs);
    mkdir(&opts.out)?;
    let (when, observations) = if opts.from.is_empty() {
        (stamp.clone(), visit(opts, &sites, &stamp).await?)
    } else {
        let mut when = String::new();
        let mut all = Vec::new();
        for from in &opts.from {
            let (w, seen) = saved(&read(from)?)
                .map_err(|e| AgentbenchError::Runner(format!("{}: {e}", from.display())))?;
            if when.is_empty() {
                when = w.unwrap_or_else(|| stamp.clone());
            }
            // A later file's visit to a site, in the same browser, replaces an earlier one.
            all.retain(|o: &Observation| {
                !seen.iter().any(|n| n.site == o.site && n.mode == o.mode)
            });
            all.extend(seen);
        }
        (when, all)
    };
    let results = report::assemble(&when, &sites, observations);
    let json = opts.out.join(format!("{stamp}.json"));
    let summary = report::markdown(&results);
    write(
        &json,
        &serde_json::to_string_pretty(&results).unwrap_or_default(),
    )?;
    write(&json.with_extension("md"), &summary)?;
    Ok((json, summary))
}

async fn visit(
    opts: &Options,
    sites: &[list::Site],
    stamp: &str,
) -> Result<Vec<Observation>, AgentbenchError> {
    let mut all = Vec::new();
    for mode in &opts.modes {
        tracing::info!(mode = mode.label(), sites = sites.len(), "visiting");
        let seen = match mode {
            Mode::On | Mode::Off => {
                let launch = tandem::Launch {
                    app: &opts.app,
                    blocking: *mode == Mode::On,
                    settle: opts.settle,
                    keep_log: opts.out.join(format!("{stamp}-{}.log", name(*mode))),
                };
                tandem::visit(&launch, sites).await?
            }
            Mode::Chrome => chrome::visit(&opts.chrome, sites, opts.settle, &opts.out).await?,
        };
        // Each leg is kept as it finishes, so a later leg that fails loses nothing.
        let leg = opts.out.join(format!("{stamp}-{}.json", name(*mode)));
        write(&leg, &serde_json::to_string(&seen).unwrap_or_default())?;
        tracing::info!(path = %leg.display(), "leg kept");
        all.extend(seen);
    }
    Ok(all)
}

/// Observations from saved text: a whole results file, with its time, or the
/// observations one leg wrote.
pub fn saved(text: &str) -> Result<(Option<String>, Vec<Observation>), serde_json::Error> {
    match serde_json::from_str::<report::Results>(text) {
        Ok(results) => Ok((Some(results.when.clone()), report::observations(results))),
        Err(_) => Ok((None, serde_json::from_str(text)?)),
    }
}

fn name(mode: Mode) -> &'static str {
    match mode {
        Mode::On => "on",
        Mode::Off => "off",
        Mode::Chrome => "chrome",
    }
}

fn mkdir(path: &Path) -> Result<(), AgentbenchError> {
    std::fs::create_dir_all(path).map_err(|source| AgentbenchError::Io {
        path: path.to_owned(),
        source,
    })
}

fn read(path: &Path) -> Result<String, AgentbenchError> {
    std::fs::read_to_string(path).map_err(|source| AgentbenchError::Io {
        path: path.to_owned(),
        source,
    })
}

fn write(path: &Path, text: &str) -> Result<(), AgentbenchError> {
    std::fs::write(path, text).map_err(|source| AgentbenchError::Io {
        path: path.to_owned(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_legs_and_results_both_read() {
        let leg = vec![Observation::new("a", Mode::Chrome)];
        let text = serde_json::to_string(&leg).unwrap();
        assert_eq!(saved(&text).unwrap(), (None, leg.clone()));
        let results = report::assemble("t", &[], leg);
        let text = serde_json::to_string(&results).unwrap();
        assert_eq!(saved(&text).unwrap().0.as_deref(), Some("t"));
        assert!(saved("{").is_err());
    }
}
