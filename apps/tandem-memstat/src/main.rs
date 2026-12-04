//! `tandem-memstat`: how much memory a running tandem uses.
//!
//! Finds every running `tandem-shell`, adds up the physical footprint
//! of each one's process tree and prints it by role. `--app` measures another
//! browser the same way, so tandem can be compared with Chrome, Arc or Brave on the
//! same Mac. Reads only. It never starts, focuses or touches a window.
//!
//! `--history` sums up the samples a running tandem keeps of itself, and
//! `--record` keeps samples the same way for any browser while `--watch` runs.

use std::io::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use clap::Parser;
use tandem_memory::{MemoryReport, format};
use tracing_subscriber::EnvFilter;

mod history;

/// The executables a tandem tree starts from.
const TANDEM: [&str; 1] = ["tandem-shell"];

/// Print the memory a running tandem, or another browser, uses.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// Measure the browser whose main executable has this name, such as
    /// "Google Chrome", "Arc" or "Brave Browser". Repeat to compare. Defaults to tandem.
    #[arg(long = "app", value_name = "NAME")]
    apps: Vec<String>,
    /// Also measure tandem when `--app` is given.
    #[arg(long)]
    with_tandem: bool,
    /// Measure the tree under this process ID instead of looking up names.
    #[arg(long, conflicts_with_all = ["apps", "with_tandem"])]
    pid: Option<i32>,
    /// List every process, not only the totals by role. Large renderers show the
    /// sites they host, from the newest sample in the history folder.
    #[arg(long, short)]
    processes: bool,
    /// Print JSON instead of a table.
    #[arg(long, conflicts_with = "watch")]
    json: bool,
    /// Sample again every this many seconds, one line per tree, until stopped.
    #[arg(long, value_name = "SECS")]
    watch: Option<u64>,
    /// With `--watch`, also append each sample to the history folder DIR, which
    /// `--history --dir DIR` reads back.
    #[arg(long, value_name = "DIR", requires = "watch")]
    record: Option<PathBuf>,
    /// Sum up the memory history instead of measuring now: sizes by role, how
    /// they moved, which sessions grew and the largest processes.
    #[arg(long, conflicts_with_all = ["watch", "pid", "processes"])]
    history: bool,
    /// With `--history`, only the last this many hours.
    #[arg(
        long,
        value_name = "HOURS",
        default_value_t = 24.0,
        requires = "history"
    )]
    since: f64,
    /// The history folder to read instead of the everyday profile's, for
    /// `--history` and for the sites `--processes` shows.
    #[arg(long, value_name = "DIR")]
    dir: Option<PathBuf>,
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()))
        .with_writer(std::io::stderr)
        .init();
    let args = Args::parse();
    if args.history {
        return history::print(&args);
    }

    let reports = measure(&args)?;
    if reports.is_empty() {
        bail!("no running {} found", names(&args).join(" or "));
    }
    let mut out = std::io::stdout().lock();
    if args.json {
        serde_json::to_writer_pretty(&mut out, &reports).context("writing json")?;
        writeln!(out)?;
    } else if args.watch.is_none() {
        for (i, report) in reports.iter().enumerate() {
            if i > 0 {
                writeln!(out)?;
            }
            let sites = args.processes.then(|| history::sites(&args, report));
            write!(out, "{}", format::table(report, sites.as_ref()))?;
        }
    }

    let Some(secs) = args.watch else {
        return Ok(());
    };
    let start = Instant::now();
    loop {
        let at = tandem_memory::history::now();
        for report in measure(&args)? {
            if let Some(dir) = &args.record {
                let sample = tandem_memory::history::Sample::new(
                    &report,
                    at,
                    None,
                    &tandem_memory::history::Sites::new(),
                );
                tandem_memory::history::append(dir, &sample)
                    .with_context(|| format!("recording to {}", dir.display()))?;
            }
            writeln!(
                out,
                "+{:>5}s  {}",
                start.elapsed().as_secs(),
                format::line(&report)
            )?;
        }
        out.flush()?;
        std::thread::sleep(Duration::from_secs(secs.max(1)));
    }
}

fn names(args: &Args) -> Vec<&str> {
    let mut names: Vec<&str> = args.apps.iter().map(String::as_str).collect();
    if names.is_empty() || args.with_tandem {
        names.extend(TANDEM);
    }
    names
}

fn measure(args: &Args) -> anyhow::Result<Vec<MemoryReport>> {
    if let Some(pid) = args.pid {
        return Ok(vec![tandem_memory::measure(pid).context("measuring")?]);
    }
    tandem_memory::measure_named(&names(args)).context("measuring")
}
