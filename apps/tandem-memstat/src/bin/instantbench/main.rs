//! `tandem-instantbench`: how instant navigations feel, in tandem and Chrome,
//! in seconds per run.
//!
//! Each run launches a browser in the background on a fresh profile, with
//! DevTools on a free port, and visits a dozen real sites in one tab. On each it
//! clicks a link as a person does, goes back, then forward. A probe in every
//! document reads when the new page first painted, or when a page restored from
//! the back/forward cache drew its first frame, and how it was served. The time
//! counts from the input. The whole process tree's memory is sampled through
//! the run. Sites are replayed from a local recording by default, with a fixed
//! round trip added, so runs are repeatable and need no network.
//!
//! Before that, the tab phase types addresses in new tabs and returns to tabs
//! loaded and unloaded, through tandem's instant driver or Chrome's DevTools.
//! See `tabs.rs`.
//!
//! `--open` measures how long web apps take to open instead, and where the
//! wait goes. See `open/`.
//!
//! `--ab "FLAG=0" "FLAG=1" --rounds 3` runs two tandem variants in turn
//! and prints B minus A per round. More variants run as C, D and on, each
//! compared with A. Callers hold the measurement lock, which
//! `just instant-bench` takes. See docs/performance.md, Instant navigations.

mod app;
mod drive;
mod hands;
mod open;
mod orphans;
mod pointer;
mod record;
mod replay;
mod run;
mod sites;
mod summary;
mod tabs;
mod timing;
mod trace;
mod walk;

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, bail};
use clap::Parser;
use serde::Serialize;
use tandem_memstat::browser::Browser;
use tandem_memstat::host::{self, Machine};
use tracing_subscriber::EnvFilter;

use crate::record::Run;

/// A/B labels, in order.
const LABELS: [&str; 8] = ["A", "B", "C", "D", "E", "F", "G", "H"];

/// A variant's Chromium switches, such as
/// `TANDEM_CHROMIUM_SWITCHES=--enable-features=BackForwardCacheSize:cache_size/6`.
const SWITCHES_PREFIX: &str = "TANDEM_CHROMIUM_SWITCHES=";

/// The repo root.
const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

#[derive(Debug, Parser)]
#[command(about = "Measure how instant navigations feel, in tandem and Chrome")]
struct Args {
    /// The tandem bundle.
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/bundle/tandem-shell.app"))]
    app: PathBuf,
    /// Browsers to run, in turn: `tandem`, `chrome`, or a path to a Chromium app.
    #[arg(long = "browser", default_value = "tandem")]
    browsers: Vec<String>,
    /// Two or more tandem variants to compare, each a space separated list of
    /// `NAME=value`, such as `--ab "FLAG=0" "FLAG=1"`. Empty quotes run
    /// tandem as it ships. Labelled A, B, C and on; each is compared with A.
    #[arg(long, num_args = 2..=8, value_names = ["A", "B"], allow_hyphen_values = true)]
    ab: Option<Vec<String>>,
    /// Rounds. Each runs every browser, or A and B, once, in a rotating order.
    #[arg(long, visible_alias = "runs", default_value_t = 1)]
    rounds: usize,
    /// Visit the first N sites of `bench/instant-sites.txt`, 6 by default, or
    /// with `--open` of `bench/open-sites.txt`, all by default.
    #[arg(long)]
    sites: Option<usize>,
    /// Keep every browser's log in `target/instantbench/logs`, not only a failed
    /// run's.
    #[arg(long)]
    keep_logs: bool,
    /// Visit only sites whose start page contains this. Repeat for more.
    #[arg(long)]
    site: Vec<String>,
    /// Load the live sites instead of the recording.
    #[arg(long)]
    live: bool,
    /// The open benchmark instead of the phases: how long each page of
    /// `bench/open-sites.txt` takes to open cold, back in its live tab and on
    /// a return in a fresh renderer, replayed with each response's recorded
    /// server time. With `--trace`, an extra traced pass breaks the wait
    /// down. See `open/`.
    #[arg(long)]
    open: bool,
    /// Record the live sites again, then exit.
    #[arg(long)]
    record: bool,
    /// The round trip the replay adds to each request, in ms. A new connection
    /// waits two more, for the TCP and TLS handshakes.
    #[arg(long, default_value_t = replay::DEFAULT_RTT_MS)]
    rtt_ms: u64,
    /// Phases to run: `links` (a link, back, forward in one tab), `tabs`
    /// (addresses typed in new tabs, returning to loaded and unloaded tabs) and
    /// `walk` (every site in one tab, then back through all of them and
    /// forward again, with why the back/forward cache missed). `walk` is not
    /// run unless asked for. `app` clicks through sites that route their own
    /// links, such as YouTube and GitHub, from `bench/instant-app-sites.txt`,
    /// and needs `--live`. See `app.rs`.
    #[arg(long, value_delimiter = ',', default_value = "tabs,links")]
    phases: Vec<String>,
    /// Sites in the tab phase, at most, from the second.
    #[arg(long, default_value_t = 4)]
    tab_sites: usize,
    /// In the tab phase, each tab follows its link before it unloads, and after
    /// the unloaded return steps back: `back after return`. Off by default, so
    /// the unloaded return stays comparable with older runs.
    #[arg(long)]
    back_after_return: bool,
    /// In the tab phase, press an unloaded tab's row with no hover first, as a
    /// keyboard switch comes, so nothing loads it ahead and its last frame
    /// covers the load.
    #[arg(long)]
    no_row_hover: bool,
    /// Seeds each tandem run's fresh profile with a copy of this history file,
    /// so history-based loading ahead has something to go on. Local only: the
    /// copy lives in the run's temp profile and only its visit count is logged.
    #[arg(long)]
    seed_history: Option<PathBuf>,
    /// The pointer in the link phase: `straight` moves to the link and rests
    /// 120 ms, `human` follows a seeded person's path (see `pointer.rs`).
    #[arg(long, default_value = "straight", value_parser = ["straight", "human"])]
    pointer: String,
    /// The seed of the human pointer's paths in the first round. Each later
    /// round adds one, the same for every browser in it.
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// Where to write the results. Defaults to `target/instantbench/<time>.json`.
    #[arg(long)]
    out: Option<PathBuf>,
    /// Writes a Chromium trace of each link click into this folder, one file per
    /// click, for `scripts/dev/activation-breakdown.py`. With `--open`, takes
    /// no folder and adds a traced pass after the rounds, one run per browser
    /// labelled `traced`, which breaks each visit's wait down. Tracing costs
    /// time, so a traced run's numbers are not results. See `trace.rs`.
    #[arg(long, num_args = 0..=1)]
    trace: Option<Option<PathBuf>>,
}

/// Everything a benchmark run wrote.
#[derive(Debug, Serialize)]
struct Output<'a> {
    started: u64,
    machine: Machine,
    mode: &'static str,
    /// `open` for the open benchmark, else `navigations`.
    bench: &'static str,
    pointer: &'a str,
    rtt_ms: Option<u64>,
    sites: Vec<&'a str>,
    summary: Vec<summary::LabelSummary>,
    /// Each variant after A, minus A.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    diffs: Vec<(String, summary::Diff)>,
    runs: &'a [Run],
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_writer(std::io::stderr)
        .init();
    let args = Args::parse();
    orphans::sweep();
    let started = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let mut all =
        sites::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/instant-sites.txt"))?;
    if args.site.is_empty() {
        all.truncate(args.sites.unwrap_or(6));
    } else {
        all.retain(|s| args.site.iter().any(|f| s.start.contains(f.as_str())));
    }
    let mut pages = Vec::new();
    if args.open {
        pages = open::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/open-sites.txt"))?;
        if args.site.is_empty() {
            pages.truncate(args.sites.unwrap_or(usize::MAX));
        } else {
            pages.retain(|p| args.site.iter().any(|f| p.contains(f.as_str())));
        }
        all.clear();
        anyhow::ensure!(!pages.is_empty(), "no sites to open");
    }
    let want_app = args.phases.iter().any(|p| p == "app");
    let mut apps = if want_app {
        app::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/instant-app-sites.txt"))?
    } else {
        Vec::new()
    };
    if want_app && !args.site.is_empty() {
        apps.retain(|s| args.site.iter().any(|f| s.start.contains(f.as_str())));
    }
    if want_app && !args.live && !args.record {
        bail!("the app phase needs --live: a recording cannot answer an app's API calls");
    }
    if all.is_empty() && apps.is_empty() && pages.is_empty() {
        bail!("no sites to visit");
    }
    let archive = if args.open {
        replay::open_archive_dir()
    } else {
        replay::archive_dir()
    };
    if args.record {
        let chrome = Browser::resolve("chrome", &args.app)?;
        if args.open {
            return replay::record::record_open(&chrome, &pages, &archive, &open::CONSENT);
        }
        return replay::record::record(&chrome, &all, &archive);
    }
    let rtt = std::time::Duration::from_millis(args.rtt_ms);
    let replay_switches = if args.live {
        Vec::new()
    } else {
        let pace = if args.open {
            replay::Pace::Recorded { rtt }
        } else {
            replay::Pace::Fixed { rtt }
        };
        let server = replay::serve(&archive, pace)?;
        server.switches()
    };
    let log_dir = Path::new(REPO).join("target/instantbench/logs");
    let click_traces = match &args.trace {
        Some(Some(dir)) => Some(dir.clone()),
        Some(None) if !args.open => {
            Some(Path::new(REPO).join(format!("target/instantbench/traces/{started}")))
        }
        _ => None,
    };
    let opened = args.open.then_some(open::Plan {
        pages: &pages,
        trace: false,
    });
    let plan = run::Plan {
        sites: &all,
        replay_switches,
        log_dir: &log_dir,
        keep_logs: args.keep_logs,
        tabs: !args.open && args.phases.iter().any(|p| p == "tabs"),
        tab_sites: args.tab_sites,
        back_after_return: args.back_after_return,
        row_hover: !args.no_row_hover,
        links: !args.open && args.phases.iter().any(|p| p == "links"),
        walk: !args.open && args.phases.iter().any(|p| p == "walk"),
        apps: &apps,
        seed_history: args.seed_history.as_deref(),
        human: (args.pointer == "human").then_some(args.seed),
        trace: if args.open {
            None
        } else {
            click_traces.as_deref()
        },
        open: opened,
    };
    // Each entry: label, browser.
    let mut entries: Vec<(String, Browser)> = Vec::new();
    if let Some(ab) = &args.ab {
        for (label, env) in LABELS.iter().zip(ab) {
            let mut tandem = Browser::resolve("tandem", &args.app)?;
            // Chromium switches join the ones each run sets, never replace them.
            let (switches, vars): (Vec<&str>, Vec<&str>) = env
                .split_whitespace()
                .partition(|v| v.starts_with(SWITCHES_PREFIX));
            tandem.env = vars.into_iter().map(str::to_owned).collect();
            let switches: Vec<&str> = switches
                .iter()
                .filter_map(|v| v.strip_prefix(SWITCHES_PREFIX))
                .collect();
            tandem.switches = (!switches.is_empty()).then(|| switches.join(" "));
            entries.push(((*label).to_owned(), tandem));
        }
    } else {
        for spec in &args.browsers {
            let browser = Browser::resolve(spec, &args.app)?;
            entries.push((browser.name.clone(), browser));
        }
    }
    let _awake = host::keep_awake();
    let mut runs = Vec::new();
    for round in 1..=args.rounds {
        for (label, browser) in host::rotated(&entries, round - 1) {
            tracing::info!(label, round, "run starting");
            match run::run(browser, label, round, &plan) {
                Ok(run) => {
                    let missed = run.navs.iter().filter(|n| n.ms.is_none()).count();
                    tracing::info!(
                        label,
                        round,
                        secs = format!("{:.1}", run.wall_ms / 1000.0),
                        navs = run.navs.len(),
                        missed,
                        "run done"
                    );
                    runs.push(run);
                }
                Err(error) => {
                    tracing::error!(label, round, error = %format!("{error:#}"), "run failed");
                }
            }
        }
    }
    if args.open && args.trace.is_some() {
        let traced = run::Plan {
            open: Some(open::Plan {
                pages: &pages,
                trace: true,
            }),
            ..plan
        };
        for (label, browser) in &entries {
            let label = format!("{label} traced");
            tracing::info!(label, "traced run starting");
            match run::run(browser, &label, 1, &traced) {
                Ok(run) => runs.push(run),
                Err(error) => {
                    tracing::error!(label, error = %format!("{error:#}"), "run failed");
                }
            }
        }
    }
    if !args.live && replay::misses() > 0 {
        tracing::info!(
            requests = replay::misses(),
            "requests not in the recording got a 404. RUST_LOG=debug names them"
        );
    }
    if runs.is_empty() {
        bail!("no run finished");
    }
    let summaries = summary::summarize(&runs);
    let diffs: Vec<(String, summary::Diff)> = args.ab.as_ref().map_or_else(Vec::new, |ab| {
        LABELS[1..ab.len()]
            .iter()
            .map(|b| ((*b).to_owned(), summary::diff(&runs, "A", b)))
            .collect()
    });
    let out = args
        .out
        .clone()
        .unwrap_or_else(|| Path::new(REPO).join(format!("target/instantbench/{started}.json")));
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = summary::render(&summaries);
    for (b, diff) in &diffs {
        text.push_str(&summary::render_diff(diff, "A", b));
    }
    let output = Output {
        started,
        machine: host::machine(),
        mode: if args.live { "live" } else { "replay" },
        bench: if args.open { "open" } else { "navigations" },
        pointer: &args.pointer,
        rtt_ms: (!args.live).then_some(args.rtt_ms),
        sites: if args.open {
            pages.iter().map(String::as_str).collect()
        } else {
            all.iter().map(|s| s.start.as_str()).collect()
        },
        summary: summaries,
        diffs,
        runs: &runs,
    };
    std::fs::write(&out, serde_json::to_string_pretty(&output)?)
        .with_context(|| format!("writing {}", out.display()))?;
    let mut stdout = std::io::stdout();
    std::io::Write::write_all(&mut stdout, text.as_bytes())?;
    std::io::Write::write_all(
        &mut stdout,
        format!("results: {}\n", out.display()).as_bytes(),
    )?;
    Ok(())
}
