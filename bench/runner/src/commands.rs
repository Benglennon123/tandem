//! The runner's commands that share a suite run: `run` and `gap` go through [`drive`],
//! which stops cleanly on a signal. `size` and `gap` are the quick benchmark's two
//! tiers. See `bench/docs/methodology.md`.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context as _;
use tandem_agentbench::run::{self, Suite, driver::Driver};
use tandem_agentbench::server::AppState;
use tandem_agentbench::task;
use tokio::signal::unix::{Signal, SignalKind, signal};

use crate::{DEFAULT_MODEL, git_build, workspace_root};

/// Runs a suite until it ends or a stop signal comes. On a signal it quits the bench
/// app and exits with 128 plus the signal's number.
pub(crate) async fn drive(suite: Suite, state: AppState) -> anyhow::Result<run::results::Results> {
    let mut stop = StopSignals::new().context("listening for stop signals")?;
    let mut suite = Box::pin(run::run_suite(suite, Arc::new(state)));
    tokio::select! {
        res = &mut suite => res.context("running the suite"),
        (name, number) = stop.recv() => {
            // Dropping the suite drops its app guard, which quits the app and
            // removes its run folder before this returns.
            drop(suite);
            let cleaned = run::app::quit_on_drop();
            tracing::warn!(signal = name, cleaned, "runner stopped, bench apps cleaned up");
            std::process::exit(128 + number);
        }
    }
}

/// Fails when the suite stopped early on the driver's usage limit.
pub(crate) fn stopped(results: &run::results::Results) -> anyhow::Result<()> {
    if let Some(reason) = &results.stopped {
        anyhow::bail!(
            "stopped by the driver's usage limit after {} runs: {reason}. The runs done are kept in target/agentbench/{}.json, and no other run was scored",
            results.runs.len(),
            results.started
        );
    }
    Ok(())
}

/// Runs the gap check, or makes its reference, and prints the report.
pub(crate) async fn gap(
    reference: bool,
    accept: bool,
    from: Option<PathBuf>,
    claude: PathBuf,
    app: &std::path::Path,
) -> anyhow::Result<()> {
    use run::gap::{self, Side};
    let root = workspace_root()?;
    let side = if reference {
        Side::Reference
    } else {
        Side::Tandem
    };
    let kept_file = match side {
        Side::Reference => gap::reference_file(&root),
        Side::Tandem => gap::accepted_file(&root),
    };
    let now = match from {
        Some(file) => gap::read(&file)?.with_context(|| format!("no file {}", file.display()))?,
        None => {
            let last = gap::read(&kept_file)?;
            let plan = gap::plan(side, last.as_ref());
            writeln!(std::io::stdout().lock(), "{plan}").context("writing the plan")?;
            let all = task::load_dir(&tandem_agentbench::bench_dir().join("tasks"))
                .context("loading tasks")?;
            let tasks = gap::TASKS
                .iter()
                .map(|id| all.iter().find(|t| t.id == *id).cloned())
                .collect::<Option<Vec<_>>>()
                .context("a gap task is missing")?;
            let suite = Suite {
                harnesses: vec![side.harness()],
                tasks,
                repeats: 1,
                driver: Driver {
                    claude,
                    model: Some(DEFAULT_MODEL.to_owned()),
                    timeout: Duration::from_secs(300),
                },
                app: std::path::absolute(app).context("resolving the app path")?,
                out: root.join("target/agentbench"),
                build: git_build(&root),
                replay: false,
            };
            let results = drive(suite, AppState::from_bench(all)).await?;
            stopped(&results)?;
            results
        }
    };
    if side == Side::Reference {
        gap::keep(&kept_file, &now)?;
        tracing::info!(file = %kept_file.display(), "browser-use reference kept");
        return Ok(());
    }
    let accepted = gap::read(&gap::accepted_file(&root))?;
    let reference_run = gap::read(&gap::reference_file(&root))?;
    let mut out = std::io::stdout().lock();
    out.write_all(gap::markdown(&now, accepted.as_ref(), reference_run.as_ref()).as_bytes())
        .context("writing the report")?;
    for warning in gap::warnings(&now, accepted.as_ref(), reference_run.as_ref()) {
        tracing::warn!("{warning}");
    }
    if accept {
        gap::keep(&gap::accepted_file(&root), &now)?;
        tracing::info!("this run is now the accepted one");
    }
    Ok(())
}

/// Runs the size check, prints its report, and fails on a result past its budget.
pub(crate) async fn size(
    app: &std::path::Path,
    update: bool,
    probe: Option<&std::path::Path>,
) -> anyhow::Result<()> {
    use tandem_agentbench::size;
    let dir = tandem_agentbench::bench_dir();
    let all = task::load_dir(&dir.join("tasks")).context("loading tasks")?;
    let state = Arc::new(AppState::from_bench(all));
    let app = std::path::absolute(app).context("resolving the app path")?;
    if let Some(dir) = probe {
        let keep = workspace_root()?.join("target/agentbench/probe");
        let measured = size::measure(&app, dir, &keep, state, true)
            .await
            .context("running the probe scripts")?;
        let mut out = std::io::stdout().lock();
        for m in &measured {
            writeln!(out, "== {} ({} bytes)\n{}\n", m.name, m.bytes, m.text)
                .context("writing the results")?;
        }
        return Ok(());
    }
    let scripts = size::default_dir();
    let keep = workspace_root()?.join("target/agentbench/size");
    let budgets_file = scripts.join(size::budget::FILE);
    let budgets = size::budget::read(&budgets_file).context("reading the budgets")?;
    let measured = size::measure(&app, &scripts, &keep, state, false)
        .await
        .context("running the size scripts")?;
    let (report, failed) = size::report(&measured, &budgets);
    std::io::stdout()
        .lock()
        .write_all(report.as_bytes())
        .context("writing the report")?;
    tracing::info!(results = %keep.display(), "each script's result is kept");
    if update {
        let text = size::budget::render(&size::budgets_of(&measured));
        std::fs::write(&budgets_file, text)
            .with_context(|| format!("writing {}", budgets_file.display()))?;
        tracing::info!(file = %budgets_file.display(), "budgets updated");
        return Ok(());
    }
    anyhow::ensure!(!failed, "a size script's result grew past its budget");
    Ok(())
}

/// SIGTERM, SIGINT and SIGHUP, the signals that stop a run.
struct StopSignals {
    term: Signal,
    int: Signal,
    hup: Signal,
}

impl StopSignals {
    /// Starts listening. From here these signals no longer end the process on their own.
    fn new() -> std::io::Result<Self> {
        Ok(Self {
            term: signal(SignalKind::terminate())?,
            int: signal(SignalKind::interrupt())?,
            hup: signal(SignalKind::hangup())?,
        })
    }

    /// The first stop signal, by name and number.
    async fn recv(&mut self) -> (&'static str, i32) {
        tokio::select! {
            _ = self.term.recv() => ("SIGTERM", 15),
            _ = self.int.recv() => ("SIGINT", 2),
            _ = self.hup.recv() => ("SIGHUP", 1),
        }
    }
}
