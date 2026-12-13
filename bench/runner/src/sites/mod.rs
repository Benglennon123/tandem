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
pub mod local;
pub mod logscan;
pub mod observe;
pub mod regress;
pub mod report;
pub mod runs;
pub mod signals;
pub mod tailor;
pub mod tandem;
pub mod verdict;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::error::AgentbenchError;
use observe::{Mode, Observation};

/// The in-page probe, `bench/sites/probe.js`.
pub const PROBE: &str = include_str!("../../../sites/probe.js");

/// Waits until a page is ready to read, `bench/sites/ready.js`.
pub const READY: &str = include_str!("../../../sites/ready.js");

/// One journey step, run in the page, `bench/sites/journey.js`.
pub const JOURNEY: &str = include_str!("../../../sites/journey.js");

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
    /// The longest a page may take, after it loads, to be ready to read.
    pub settle: Duration,
    /// How many apps, or Chromes, share each browser's sites.
    pub jobs: usize,
    /// The Chrome app, for the baseline.
    pub chrome: PathBuf,
    /// Where results go.
    pub out: PathBuf,
    /// Judge these saved results again instead of visiting: results files, or the
    /// file one leg writes, merged.
    pub from: Vec<PathBuf>,
    /// How many times each browser visits each site.
    pub runs: u32,
    /// A kept results file to compare with, reporting only what changed.
    pub baseline: Option<PathBuf>,
    /// Variables for tandem's environment, such as `RUST_LOG=debug`.
    pub env: Vec<(String, String)>,
    /// Tailor files to put in tandem's profile, so they apply to the pages visited.
    pub tailors: Vec<PathBuf>,
}

/// What a run wrote.
pub struct Written {
    /// The results file.
    pub json: PathBuf,
    /// The summary.
    pub summary: String,
    /// What changed against the baseline, when there was one.
    pub changes: Option<String>,
}

/// Runs the suite and writes `<out>/<time>.json` and `.md`, and with a baseline
/// `<time>-changes.md`.
pub async fn run(opts: &Options) -> Result<Written, AgentbenchError> {
    let sites = list::load(&opts.sites)?;
    let sites = list::only(sites, &opts.only).map_err(AgentbenchError::Runner)?;
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let stamp = crate::run::results::utc_stamp(secs);
    mkdir(&opts.out)?;
    let (when, observations) = if opts.from.is_empty() {
        // Local feature pages are served here, on 127.0.0.1, while the run lasts.
        let server = if sites.iter().any(list::Site::is_local) {
            Some(local::Server::start().await?)
        } else {
            None
        };
        let visiting: Vec<list::Site> = match &server {
            Some(server) => sites.iter().map(|s| server.place(s)).collect(),
            None => sites.clone(),
        };
        let seen = visit(opts, &visiting, &stamp).await;
        drop(server);
        (stamp.clone(), seen?)
    } else {
        let mut when = String::new();
        let mut all = Vec::new();
        for from in &opts.from {
            let (w, seen) = saved(&read(from)?)
                .map_err(|e| AgentbenchError::Runner(format!("{}: {e}", from.display())))?;
            if when.is_empty() {
                when = w.unwrap_or_else(|| stamp.clone());
            }
            // A later file's visit to a site, in the same browser and run, replaces an
            // earlier one.
            all.retain(|o: &Observation| {
                !seen
                    .iter()
                    .any(|n| n.site == o.site && n.mode == o.mode && n.run == o.run)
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
    let changes = match &opts.baseline {
        Some(path) => {
            let (when, seen) = saved(&read(path)?)
                .map_err(|e| AgentbenchError::Runner(format!("{}: {e}", path.display())))?;
            let before = report::assemble(when.as_deref().unwrap_or("baseline"), &sites, seen);
            let text = regress::markdown(&before, &results);
            write(&opts.out.join(format!("{stamp}-changes.md")), &text)?;
            Some(text)
        }
        None => None,
    };
    Ok(Written {
        json,
        summary,
        changes,
    })
}

async fn visit(
    opts: &Options,
    sites: &[list::Site],
    stamp: &str,
) -> Result<Vec<Observation>, AgentbenchError> {
    let opts = Arc::new(opts.clone());
    let sites: Arc<[list::Site]> = sites.into();
    let mut all = Vec::new();
    // Each run visits every site in every browser before the next starts. Within a
    // run, every browser runs at once, each split into `jobs` apps or Chromes with a
    // share of the sites. Each browser starts at a different point in the list, so a
    // site does not get several visits at the same moment.
    for run in 0..opts.runs.max(1) {
        let mut set = tokio::task::JoinSet::new();
        for (m, mode) in opts.modes.iter().copied().enumerate() {
            for (shard, picks) in shards(sites.len(), opts.jobs, m, opts.modes.len())
                .into_iter()
                .enumerate()
            {
                let (opts, sites, stamp) =
                    (Arc::clone(&opts), Arc::clone(&sites), stamp.to_owned());
                set.spawn(async move {
                    let part: Vec<list::Site> = picks.iter().map(|&i| sites[i].clone()).collect();
                    let seen = visit_leg(&opts, &part, &stamp, mode, run, shard).await;
                    (m, picks, seen)
                });
            }
        }
        let mut found: Vec<(usize, usize, Observation)> = Vec::new();
        while let Some(done) = set.join_next().await {
            let (m, picks, seen) =
                done.map_err(|e| AgentbenchError::Runner(format!("a leg stopped: {e}")))?;
            for (i, obs) in picks.into_iter().zip(seen?) {
                found.push((m, i, obs));
            }
        }
        // Back in list order, one browser after another, as a run one at a time gives.
        found.sort_by_key(|(m, i, _)| (*m, *i));
        all.extend(found.into_iter().map(|(_, _, obs)| obs));
        for mode in &opts.modes {
            // Each browser's visits are kept as the run finishes.
            let leg = opts.out.join(format!("{stamp}-{}.json", name(*mode)));
            let mine: Vec<&Observation> = all.iter().filter(|o| o.mode == *mode).collect();
            write(&leg, &serde_json::to_string(&mine).unwrap_or_default())?;
            tracing::info!(path = %leg.display(), run, "leg kept");
        }
    }
    Ok(all)
}

/// Splits `len` sites into at most `jobs` shares, as indexes into the list, for
/// browser `m` of `modes`. The list is turned so each browser starts a different part
/// of it, then dealt out in turn, so each share is a spread of the list.
fn shards(len: usize, jobs: usize, m: usize, modes: usize) -> Vec<Vec<usize>> {
    let jobs = jobs.clamp(1, len.max(1));
    let turn = len * m / modes.max(1);
    let mut out = vec![Vec::new(); jobs];
    for k in 0..len {
        out[k % jobs].push((k + turn) % len);
    }
    out.retain(|s| !s.is_empty());
    out
}

/// One browser's visit to `sites`, in run `run`, as share `shard` of the list.
async fn visit_leg(
    opts: &Options,
    sites: &[list::Site],
    stamp: &str,
    mode: Mode,
    run: u32,
    shard: usize,
) -> Result<Vec<Observation>, AgentbenchError> {
    tracing::info!(
        mode = mode.label(),
        run,
        shard,
        sites = sites.len(),
        "visiting"
    );
    let suffix = if run == 0 {
        String::new()
    } else {
        format!("-{}", run + 1)
    };
    let tag = format!("{}{suffix}-{shard}", name(mode));
    let mut seen = match mode {
        Mode::On | Mode::Off => {
            let launch = tandem::Launch {
                app: &opts.app,
                blocking: mode == Mode::On,
                settle: opts.settle,
                env: &opts.env,
                tailors: &opts.tailors,
                keep_log: opts.out.join(format!("{stamp}-{tag}.log")),
            };
            tandem::visit(&launch, sites).await?
        }
        Mode::Chrome => chrome::visit(&opts.chrome, sites, opts.settle, &opts.out, &tag).await?,
    };
    for obs in &mut seen {
        obs.run = run;
    }
    Ok(seen)
}

/// The newest kept results file of the main list in `<bench>/baselines/sites/`, named
/// by its date alone, such as `2026-12-05.json`. The other suites' files, such as
/// `2026-12-05-wide.json.gz`, carry a suffix and are passed by name.
pub fn newest_baseline(bench: &Path) -> Option<PathBuf> {
    let dir = bench.join("baselines/sites");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| is_dated(p))
        .collect();
    files.sort();
    files.pop()
}

/// Whether `path` is named `YYYY-MM-DD.json`.
fn is_dated(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let Some(date) = name.strip_suffix(".json") else {
        return false;
    };
    date.len() == 10
        && date.char_indices().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == '-'
            } else {
                c.is_ascii_digit()
            }
        })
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
    fn shares_cover_every_site_once_and_browsers_start_apart() {
        for (len, jobs) in [(61, 4), (3, 4), (1, 1), (10, 3)] {
            for m in 0..3 {
                let mut seen: Vec<usize> = shards(len, jobs, m, 3).concat();
                seen.sort_unstable();
                assert_eq!(seen, (0..len).collect::<Vec<_>>());
            }
        }
        let first = |m| shards(61, 4, m, 3)[0][0];
        assert_eq!((first(0), first(1), first(2)), (0, 20, 40));
        assert!(shards(0, 4, 0, 1).is_empty());
    }

    #[test]
    fn the_newest_main_list_baseline_is_the_default() {
        let newest = newest_baseline(&crate::bench_dir()).unwrap();
        let name = newest.file_name().unwrap().to_str().unwrap();
        assert!(is_dated(&newest), "{name}");
        assert!(!is_dated(Path::new("2026-12-05-features.json")));
        assert!(!is_dated(Path::new("2026-12-05.md")));
    }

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
