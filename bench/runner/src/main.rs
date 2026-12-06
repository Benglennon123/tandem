//! `tandem-agentbench`: the agent benchmark's command line.
//!
//! `serve` starts the fixture server on `127.0.0.1`. `tasks` checks every task file and
//! lists them. `run` drives an agent through each harness and writes the results. See
//! `bench/docs/methodology.md`.

use std::io::Write as _;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context as _;
use clap::{Parser, Subcommand};
use commands::{drive, stopped};
use tandem_agentbench::run::{self, Suite, driver::Driver, harness::Harness};
use tandem_agentbench::server::{self, AppState};
use tandem_agentbench::task;
use tracing_subscriber::EnvFilter;

mod commands;

/// The model runs use unless told otherwise.
pub(crate) const DEFAULT_MODEL: &str = "claude-sonnet-5-5";

/// The tandem agent benchmark.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// Quit and remove bench apps and run folders whose runner is gone, then go on.
    #[arg(long, global = true)]
    clean_stale: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Serve the fixture sites on 127.0.0.1.
    Serve {
        /// Port to listen on. 0 picks a free one.
        #[arg(long, default_value_t = server::DEFAULT_PORT)]
        port: u16,
        /// Task directory. Defaults to the crate's `tasks/`.
        #[arg(long)]
        tasks: Option<PathBuf>,
    },
    /// Run tasks through harnesses and write `target/agentbench/<time>.json`.
    Run {
        /// A harness to score. Repeat for several.
        #[arg(long = "harness", value_enum, default_values_t = [Harness::Tandem])]
        harnesses: Vec<Harness>,
        /// A task ID to run. Repeat for several. All tasks by default.
        #[arg(long = "task")]
        task_ids: Vec<String>,
        /// Only tasks with this tag. Repeat for any of several.
        #[arg(long = "tag")]
        tags: Vec<String>,
        /// Runs per task.
        #[arg(long, default_value_t = 3)]
        runs: u32,
        /// The model. Sonnet 5.5 by default, since Opus uses up a subscription fast.
        #[arg(long, default_value = DEFAULT_MODEL)]
        model: Option<String>,
        /// The `claude` executable.
        #[arg(long, default_value = "claude")]
        claude: PathBuf,
        /// The tandem app bundle.
        #[arg(long, default_value = "target/bundle/tandem-shell.app")]
        app: PathBuf,
        /// The longest one task run may take, in seconds.
        #[arg(long, default_value_t = 600)]
        timeout: u64,
        /// Task directory. Defaults to the crate's `tasks/`.
        #[arg(long)]
        tasks: Option<PathBuf>,
        /// Run each tandem task twice with recipes on: a first run that may save one,
        /// then a replay with new inputs after the runner approves it.
        #[arg(long)]
        replay: bool,
    },
    /// Print a results file as the Markdown summary kept under `bench/baselines/`.
    Report {
        /// The results file.
        file: PathBuf,
        /// Where the results file is kept, as the summary names it. The file's path by default.
        #[arg(long)]
        raw: Option<String>,
    },
    /// Recompute a results file's figures from the runs' kept streams and app logs,
    /// without calling the model. Verdicts and wall times stay.
    Reanalyse {
        /// The results file. Its runs' folders sit next to it, under its stamp.
        file: PathBuf,
        /// Where to write the new file. The input file by default.
        #[arg(long)]
        out: Option<PathBuf>,
        /// The runs' folders. `<file without .json>/` by default.
        #[arg(long)]
        work: Option<PathBuf>,
    },
    /// The site compatibility suite: real sites, logged out, in tandem with blocking
    /// on and off, and optionally in Chrome. Needs the network. No model.
    Sites {
        /// The tandem app bundle.
        #[arg(long, default_value = "target/bundle/tandem-shell.app")]
        app: PathBuf,
        /// The site list. Defaults to `bench/sites/sites.toml`.
        #[arg(long)]
        sites: Option<PathBuf>,
        /// Only this site. Repeat for several.
        #[arg(long = "only")]
        only: Vec<String>,
        /// Also visit each site in stock Chrome, as a baseline.
        #[arg(long)]
        chrome: bool,
        /// Run only these legs, in this order: on, off or chrome. Repeat for several.
        /// Overrides --chrome.
        #[arg(long = "mode", value_enum)]
        mode: Vec<tandem_agentbench::sites::observe::Mode>,
        /// The Chrome app.
        #[arg(long, default_value = "/Applications/Google Chrome.app")]
        chrome_app: PathBuf,
        /// The most seconds a page may take, after it loads, to be ready to read.
        #[arg(long, default_value_t = 5)]
        settle: u64,
        /// How many apps, or Chromes, share each browser's sites. Every browser runs
        /// at once.
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        /// Where results go.
        #[arg(long, default_value = "target/site-compat")]
        out: PathBuf,
        /// Visit each site this many times in each browser. A site works if most runs
        /// do, and is marked flaky when they disagree.
        #[arg(long, default_value_t = 1)]
        runs: u32,
        /// Compare with a kept results file and report only what changed. With no
        /// file, or `latest`, the newest in `bench/baselines/sites/`.
        #[arg(long, num_args = 0..=1, default_missing_value = "latest")]
        baseline: Option<PathBuf>,
        /// A variable for tandem's environment, as KEY=VALUE, such as
        /// RUST_LOG=debug. Repeat for several.
        #[arg(long = "env", value_parser = key_value)]
        env: Vec<(String, String)>,
        /// A tailor to approve in tandem's profile, as a JSON body. Repeat for several.
        /// `bench/sites/tailors/` holds the kept ones.
        #[arg(long = "tailor")]
        tailor: Vec<PathBuf>,
        /// Judge saved results again, with the current site list, without visiting.
        /// A results file or one leg's file. Repeat to merge legs run apart.
        #[arg(long)]
        from: Vec<PathBuf>,
    },
    /// Tier 1: run the size scripts on a background app and check their result bytes
    /// against `size/budgets.toml`. No model.
    Size {
        /// The tandem app bundle.
        #[arg(long, default_value = "target/bundle/tandem-shell.app")]
        app: PathBuf,
        /// Write the measured bytes as the new budgets.
        #[arg(long)]
        update: bool,
        /// Run the scripts in this folder instead, and print each result, errors
        /// included, with no budgets. For trying a change out.
        #[arg(long)]
        probe: Option<PathBuf>,
    },
    /// Tier 2: four gap tasks, one run each on tandem, set against the kept browser-use
    /// reference and tandem's last accepted run in `bench/baselines/gap/`.
    Gap {
        /// Run browser-use instead, and keep it as the new reference.
        #[arg(long, conflicts_with_all = ["accept", "from"])]
        reference: bool,
        /// Keep this tandem run as the accepted one.
        #[arg(long)]
        accept: bool,
        /// Report on a tandem results file already made, without running the model.
        #[arg(long)]
        from: Option<PathBuf>,
        /// The `claude` executable.
        #[arg(long, default_value = "claude")]
        claude: PathBuf,
        /// The tandem app bundle.
        #[arg(long, default_value = "target/bundle/tandem-shell.app")]
        app: PathBuf,
    },
    /// The release benchmark: the protocol in `bench/release/protocol.toml`, run in its
    /// shuffled order, then what it supports. See `bench/docs/release.md`.
    Release {
        /// Finish this results file, stopped early, instead of starting a new run.
        #[arg(long, conflicts_with = "from")]
        resume: Option<PathBuf>,
        /// Report on this results file, without running the model.
        #[arg(long)]
        from: Option<PathBuf>,
        /// Run on a build with uncommitted changes. Its report makes no claim.
        #[arg(long)]
        allow_dirty: bool,
        /// Print the plan and stop.
        #[arg(long)]
        dry_run: bool,
        /// The `claude` executable.
        #[arg(long, default_value = "claude")]
        claude: PathBuf,
        /// The tandem app bundle.
        #[arg(long, default_value = "target/bundle/tandem-shell.app")]
        app: PathBuf,
    },
    /// Check every task file and list the tasks.
    Tasks {
        /// Task directory. Defaults to the crate's `tasks/`.
        #[arg(long)]
        tasks: Option<PathBuf>,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_writer(std::io::stderr)
        .init();

    let args = Args::parse();
    if args.clean_stale {
        let cleaned = run::app::stale::clean(&run::app::stale::scan());
        tracing::info!(cleaned, "stale bench runs cleaned");
    } else if matches!(args.command, Some(Command::Run { .. })) {
        run::app::stale::report(&run::app::stale::scan());
    }
    let Some(command) = args.command else {
        anyhow::ensure!(args.clean_stale, "no command. See --help");
        return Ok(());
    };
    match command {
        Command::Serve { port, tasks } => {
            let dir = tasks.unwrap_or_else(|| tandem_agentbench::bench_dir().join("tasks"));
            let tasks = task::load_dir(&dir).context("loading tasks")?;
            let state = Arc::new(AppState::from_bench(tasks));
            let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
            tracing::info!(url = %format!("http://{addr}/"), "open this for the task list");
            tokio::select! {
                res = server::serve(addr, state) => res.context("fixture server stopped")?,
                _ = tokio::signal::ctrl_c() => tracing::info!("shutting down"),
            }
        }
        Command::Run {
            harnesses,
            task_ids,
            tags,
            runs,
            model,
            claude,
            app,
            timeout,
            tasks,
            replay,
        } => {
            let dir = tasks.unwrap_or_else(|| tandem_agentbench::bench_dir().join("tasks"));
            let all = task::load_dir(&dir).context("loading tasks")?;
            for id in &task_ids {
                anyhow::ensure!(all.iter().any(|t| &t.id == id), "no task {id}");
            }
            let chosen: Vec<_> = all
                .iter()
                .filter(|t| task_ids.is_empty() || task_ids.contains(&t.id))
                .filter(|t| tags.is_empty() || t.tags.iter().any(|tag| tags.contains(tag)))
                .cloned()
                .collect();
            anyhow::ensure!(!chosen.is_empty(), "no task matches");
            let root = workspace_root()?;
            let app = std::path::absolute(&app).context("resolving the app path")?;
            let suite = Suite {
                harnesses,
                tasks: chosen,
                repeats: runs.max(1),
                driver: Driver {
                    claude,
                    model,
                    timeout: Duration::from_secs(timeout),
                },
                app,
                out: root.join("target/agentbench"),
                build: git_build(&root),
                replay,
                order: None,
                resume: None,
                protocol: None,
            };
            let results = drive(suite, AppState::from_bench(all)).await?;
            let mut out = std::io::stdout().lock();
            for (harness, s) in &results.by_harness {
                writeln!(
                    out,
                    "{harness:<12} passed {}/{} ({:.0}%), skipped {}, median tokens {}, steps {}, snapshot bytes {}",
                    s.passed,
                    s.runs,
                    s.pass_rate * 100.0,
                    s.skipped,
                    s.median_tokens,
                    s.median_steps,
                    s.median_snapshot_bytes
                )
                .context("writing the summary")?;
                let t = &s.tokens;
                writeln!(
                    out,
                    "{:<12} per run: fixed context {}, tool definitions {}, fixed share {:.0}%, tokens per turn {}, screenshots {}",
                    "",
                    t.median_fixed_context,
                    t.median_tool_def_tokens
                        .map_or_else(|| "unknown".to_owned(), |n| n.to_string()),
                    t.median_fixed_share * 100.0,
                    t.median_tokens_per_turn,
                    t.median_screenshots,
                )
                .context("writing the summary")?;
                let c = &t.cost_split;
                writeln!(
                    out,
                    "{:<12} cost ${:.3}: cache read ${:.3}, cache write ${:.3}, fresh ${:.3}, output ${:.3}",
                    "",
                    c.total(),
                    c.cache_read,
                    c.cache_write,
                    c.fresh,
                    c.output,
                )
                .context("writing the summary")?;
            }
            if let Some(base) = results.base_context {
                writeln!(out, "driver baseline with no tools: {base} tokens")
                    .context("writing the summary")?;
            }
            stopped(&results)?;
        }
        Command::Report { file, raw } => {
            let text = std::fs::read_to_string(&file)
                .with_context(|| format!("reading {}", file.display()))?;
            let results: run::results::Results =
                serde_json::from_str(&text).context("parsing the results file")?;
            let raw = raw.unwrap_or_else(|| file.display().to_string());
            std::io::stdout()
                .lock()
                .write_all(run::report::markdown(&results, &raw).as_bytes())
                .context("writing the report")?;
        }
        Command::Reanalyse { file, out, work } => {
            let text = std::fs::read_to_string(&file)
                .with_context(|| format!("reading {}", file.display()))?;
            let mut results: run::results::Results =
                serde_json::from_str(&text).context("parsing the results file")?;
            let work = work.unwrap_or_else(|| file.with_extension(""));
            let redone = run::analyse::reanalyse(&mut results, &work);
            let out = out.unwrap_or(file);
            let text = serde_json::to_string_pretty(&results).context("encoding the results")?;
            std::fs::write(&out, text).with_context(|| format!("writing {}", out.display()))?;
            tracing::info!(redone, runs = results.runs.len(), file = %out.display(), "reanalysed");
        }
        Command::Sites {
            app,
            sites,
            only,
            chrome,
            mode,
            chrome_app,
            settle,
            jobs,
            out,
            from,
            runs,
            baseline,
            env,
            tailor,
        } => {
            use tandem_agentbench::sites::{self, observe::Mode};
            let mut modes = vec![Mode::On, Mode::Off];
            if chrome {
                modes.push(Mode::Chrome);
            }
            if !mode.is_empty() {
                modes = mode;
            }
            let opts = sites::Options {
                app: std::path::absolute(app).context("resolving the app path")?,
                sites: sites
                    .unwrap_or_else(|| tandem_agentbench::bench_dir().join("sites/sites.toml")),
                only,
                modes,
                settle: Duration::from_secs(settle),
                jobs,
                chrome: chrome_app,
                out,
                from,
                runs,
                baseline: match baseline {
                    Some(path) if path.as_os_str() == "latest" => Some(
                        sites::newest_baseline(&tandem_agentbench::bench_dir())
                            .context("no results file in bench/baselines/sites")?,
                    ),
                    other => other,
                },
                env,
                tailors: tailor,
            };
            let written = sites::run(&opts).await?;
            let mut stdout = std::io::stdout().lock();
            match &written.changes {
                Some(changes) => writeln!(
                    stdout,
                    "{changes}\nSummary: {}\nResults: {}",
                    written.json.with_extension("md").display(),
                    written.json.display()
                )?,
                None => writeln!(
                    stdout,
                    "{}\nResults: {}",
                    written.summary,
                    written.json.display()
                )?,
            }
        }
        Command::Size { app, update, probe } => {
            commands::size(&app, update, probe.as_deref()).await?
        }
        Command::Gap {
            reference,
            accept,
            from,
            claude,
            app,
        } => commands::gap(reference, accept, from, claude, &app).await?,
        Command::Release {
            resume,
            from,
            allow_dirty,
            dry_run,
            claude,
            app,
        } => {
            commands::release(commands::Release {
                resume,
                from,
                allow_dirty,
                dry_run,
                claude,
                app,
            })
            .await?
        }
        Command::Tasks { tasks } => {
            let dir = tasks.unwrap_or_else(|| tandem_agentbench::bench_dir().join("tasks"));
            let tasks = task::load_dir(&dir).context("loading tasks")?;
            let mut out = std::io::stdout().lock();
            for task in &tasks {
                writeln!(
                    out,
                    "{:<22} {:<4} {}",
                    task.id,
                    task.max_steps,
                    task.tags.join(",")
                )
                .context("writing the task list")?;
            }
            writeln!(out, "{} tasks", tasks.len()).context("writing the task list")?;
        }
    }
    Ok(())
}

/// The workspace root, one level above `bench/`.
pub(crate) fn workspace_root() -> anyhow::Result<PathBuf> {
    let dir = tandem_agentbench::bench_dir();
    dir.parent()
        .map(PathBuf::from)
        .context("finding the workspace root")
}

/// The commit at `root`, with `-dirty` for local changes.
pub(crate) fn git_build(root: &std::path::Path) -> String {
    std::process::Command::new("git")
        .args(["describe", "--always", "--dirty"])
        .current_dir(root)
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_else(|| "unknown".to_owned())
}

/// Reads `KEY=VALUE`.
fn key_value(text: &str) -> Result<(String, String), String> {
    text.split_once('=')
        .filter(|(k, _)| !k.is_empty())
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .ok_or_else(|| format!("`{text}` is not KEY=VALUE"))
}
