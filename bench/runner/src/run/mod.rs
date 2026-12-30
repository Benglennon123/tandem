//! The runner: every chosen task, through every chosen harness, under one driver.
//!
//! It serves the fixtures in process, makes a fresh run per task attempt, launches the
//! tandem app in the background when the harness needs it, drives the agent, then
//! evaluates the task's checks against what the server recorded. It reaches a browser
//! only through the harness's MCP tools.

pub mod analyse;
pub mod app;
pub mod calls;
pub mod cost;
pub mod driver;
pub mod gap;
pub mod harness;
pub mod judge;
pub mod limit;
pub mod plan;
pub mod redact;
pub mod release;
pub mod replay;
pub mod report;
pub mod results;
pub mod transcript;
pub mod usage;

use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::json;

use crate::check::{self, Outcome};
use crate::error::AgentbenchError;
use crate::server::{self, AppState};
use crate::state::RunId;
use crate::task::Task;
use app::App;
use driver::{Driver, Job};
use harness::{Harness, RunEnv};
pub use plan::Cell;
use plan::resumable;
use replay::Phase;
use results::{HarnessInfo, Results, TaskRun};

/// What one suite run covers.
#[derive(Debug, Clone)]
pub struct Suite {
    /// The harnesses, in order.
    pub harnesses: Vec<Harness>,
    /// The tasks to run.
    pub tasks: Vec<Task>,
    /// Repeats per task.
    pub repeats: u32,
    /// The driver.
    pub driver: Driver,
    /// The tandem app bundle.
    pub app: PathBuf,
    /// Where results, logs and work directories go: `target/agentbench`.
    pub out: PathBuf,
    /// The repo's commit, for the results.
    pub build: String,
    /// Run each tandem task twice, the second time with the recipes the first saved.
    pub replay: bool,
    /// The order to run in. `None` runs each harness in turn, each task, each repeat.
    pub order: Option<Vec<Cell>>,
    /// A results file to finish. Its runs are kept and not run again, and it must match
    /// this suite's driver, build and harness versions.
    pub resume: Option<Results>,
    /// The release protocol the suite runs under, kept in the results.
    pub protocol: Option<release::Protocol>,
}

/// Runs the suite and returns the results. The file is written after every task run.
pub async fn run_suite(suite: Suite, state: Arc<AppState>) -> Result<Results, AgentbenchError> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
        .await
        .map_err(AgentbenchError::Server)?;
    let origin = format!(
        "http://{}",
        listener.local_addr().map_err(AgentbenchError::Server)?
    );
    let server = tokio::spawn(server::serve_on(listener, Arc::clone(&state)));

    let fresh = Results {
        schema: results::SCHEMA,
        base_context: None,
        started: String::new(),
        model: suite
            .driver
            .model
            .clone()
            .unwrap_or_else(|| "default".to_owned()),
        driver: format!("claude-code {}", suite.driver.version().await),
        build: suite.build.clone(),
        machine: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        harnesses: suite
            .harnesses
            .iter()
            .map(|h| HarnessInfo {
                name: h.name().to_owned(),
                version: h.version(&suite.app),
            })
            .collect(),
        stopped: None,
        protocol: suite.protocol.clone(),
        runs: Vec::new(),
        by_harness: Default::default(),
        by_tag: Default::default(),
    };
    let mut results = match suite.resume.clone() {
        Some(prior) => resumable(prior, &fresh)?,
        None => {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            Results {
                started: results::utc_stamp(now),
                ..fresh
            }
        }
    };
    let file = suite.out.join(format!("{}.json", results.started));
    let work = suite.out.join(&results.started);
    if suite.resume.is_none() {
        results.base_context = suite.driver.baseline(&work.join("baseline")).await;
        tracing::info!(base_context = ?results.base_context, "driver baseline measured");
    }
    let base_context = results.base_context;
    let done: HashSet<(String, String, u32)> = results
        .runs
        .iter()
        .map(|r| (r.harness.clone(), r.task.clone(), r.attempt))
        .collect();

    'suite: for cell in suite.cells() {
        let Cell {
            harness,
            task,
            attempt,
        } = cell;
        let task = &suite.tasks[task];
        if done.contains(&(harness.name().to_owned(), task.id.clone(), attempt)) {
            continue;
        }
        let ctx = Attempt {
            suite: &suite,
            state: &state,
            origin: &origin,
            work: &work,
            base_context,
        };
        let runs = if suite.replay && harness.needs_app() {
            let (first, kept) = ctx.run(harness, task, attempt, Phase::First, None).await;
            if hit_limit(&first) {
                vec![first]
            } else {
                let (second, _) = ctx
                    .run(harness, task, attempt, Phase::Replay, kept.as_deref())
                    .await;
                vec![first, second]
            }
        } else {
            vec![ctx.run(harness, task, attempt, Phase::Only, None).await.0]
        };
        for run in runs {
            if hit_limit(&run) {
                // Not a fail: the model refused the run. Keep what is done.
                let reason = run.answer.clone().unwrap_or_default();
                tracing::error!(
                    harness = harness.name(), task = %task.id, attempt, %reason,
                    done = results.runs.len(), "usage limit hit, stopping the suite"
                );
                results.stopped = Some(reason);
                write_results(&file, &results)?;
                break 'suite;
            }
            tracing::info!(
                harness = harness.name(), task = %task.id, attempt, phase = ?run.phase,
                passed = run.passed, skipped = run.skipped.is_some(), steps = run.steps,
                tokens = run.tokens_in + run.tokens_out, recipe_ran = run.recipe_ran,
                failures = ?run.failures, "task run done"
            );
            results.runs.push(run);
            results.summarise();
            write_results(&file, &results)?;
        }
    }
    server.abort();
    tracing::info!(file = %file.display(), "results written");
    Ok(results)
}

/// Whether a run was refused for a usage limit, so it says nothing about the harness.
fn hit_limit(run: &TaskRun) -> bool {
    run.stop.as_deref() == Some(limit::STOP)
}

/// One task attempt's shared context.
struct Attempt<'a> {
    suite: &'a Suite,
    state: &'a AppState,
    origin: &'a str,
    work: &'a Path,
    base_context: Option<u64>,
}

impl Attempt<'_> {
    /// One run of a task. In the first run of a replay pair it also returns the folder
    /// its approved recipes were kept in, for the replay run.
    async fn run(
        &self,
        harness: Harness,
        task: &Task,
        attempt: u32,
        phase: Phase,
        recipes: Option<&Path>,
    ) -> (TaskRun, Option<PathBuf>) {
        let run_id = RunId::random();
        let mut out = TaskRun {
            task: task.id.clone(),
            tags: task.tags.clone(),
            harness: harness.name().to_owned(),
            attempt,
            phase: phase.name().map(str::to_owned),
            run: run_id.as_str().to_owned(),
            ..TaskRun::default()
        };
        if task.human.is_some() && !harness.has_human_channel() {
            out.skipped = Some("the harness has no human channel".to_owned());
            return (out, None);
        }
        let started = Instant::now();
        let ctx = Drive {
            harness,
            task,
            run_id: &run_id,
            phase,
            recipes,
        };
        let kept = match self.drive(&ctx, &mut out).await {
            Ok(kept) => kept,
            Err(err) => {
                out.failures.push(err.to_string());
                None
            }
        };
        out.wall_ms = started.elapsed().as_millis() as u64;
        self.state.runs.remove(&run_id);
        (out, kept)
    }

    async fn drive(
        &self,
        ctx: &Drive<'_>,
        out: &mut TaskRun,
    ) -> Result<Option<PathBuf>, AgentbenchError> {
        let Drive {
            harness,
            task,
            run_id,
            phase,
            recipes,
        } = *ctx;
        self.state
            .runs
            .with(run_id, |r| r.set("task", json!(task.id)));
        let dir = analyse::run_dir(self.work, out);
        let scratch = dir.join("scratch");
        std::fs::create_dir_all(&scratch).map_err(|source| AgentbenchError::Io {
            path: scratch.clone(),
            source,
        })?;

        let app = if harness.needs_app() {
            // uploadFile reads only from allowed folders. The fixtures' files are one.
            let mut env = vec![(
                "TANDEM_UPLOAD_DIRS".to_owned(),
                self.state.files.display().to_string(),
            )];
            if task.approvals {
                env.push(app::approvals_on());
            }
            if phase.recipes() {
                env.push((tandem_recipes::FLAG.to_owned(), "1".to_owned()));
            }
            Some(App::launch(&self.suite.app, &env, recipes).await?)
        } else {
            None
        };
        let env = RunEnv {
            app: self.suite.app.clone(),
            socket: app.as_ref().map(App::socket),
            scratch,
            files: self.state.files.clone(),
        };
        let mcp_config = dir.join("mcp.json");
        write(&mcp_config, &harness.mcp_config(&env))?;

        let stream_log = dir.join(analyse::STREAM);
        let replaying = phase == Phase::Replay;
        let mut prompt = driver::prompt(
            &task.render_goal(&self.state.files, replaying),
            &task.start_url(self.origin, run_id),
        );
        if phase.recipes() {
            prompt.push_str("\n\n");
            prompt.push_str(replay::NOTE);
        }
        let job = Job {
            prompt,
            system_prompt: driver::SYSTEM_PROMPT,
            mcp_config: &mcp_config,
            allowed_tools: harness.allowed_tools(),
            max_turns: task.max_steps + 1,
            stream_log: Some(&stream_log),
        };
        let transcript = self.suite.driver.run(&job, |_tool| {}).await;
        let mut kept = None;
        if let (Some(app), Phase::First) = (&app, phase) {
            // The scripted human approves what the first run saved.
            let keep = dir.join(tandem_recipes::store::DIR);
            match replay::keep_and_approve(&app.profile(), &keep) {
                Ok(n) => {
                    out.recipes_saved = n;
                    kept = (n > 0).then_some(keep);
                }
                Err(err) => out.failures.push(err.to_string()),
            }
        }
        if let Some(app) = app {
            let log = dir.join(analyse::APP_LOG);
            if let Err(err) = app.shutdown(Some(&log)).await {
                out.failures.push(err.to_string());
            }
        }
        let transcript = transcript?;
        out.stop = transcript.stop.clone();
        if let Some(stop @ ("stalled" | "timeout")) = out.stop.as_deref() {
            // Whatever the page holds by then, the agent never finished.
            out.failures.push(format!("the run ended as {stop}"));
        }
        let log = std::fs::read_to_string(dir.join(analyse::APP_LOG)).ok();
        analyse::measure(out, &transcript, log.as_deref(), self.base_context);

        let snap = self.state.runs.with(run_id, |r| r.clone());
        out.final_url = snap.last_location();
        let base = run_id.base();
        let verdict = check::evaluate(
            task.checks(replaying),
            &Outcome {
                base: &base,
                final_url: out.final_url.as_deref(),
                answer: out.answer.as_deref(),
                state: snap.facts(),
            },
        );
        out.passed = verdict.passed && out.failures.is_empty();
        out.failures.extend(verdict.failures);
        for check in task.checks(replaying) {
            if let check::Check::Judge { reference } = check {
                let goal = task.render_goal(&self.state.files, replaying);
                let said = judge::judge(
                    &self.suite.driver,
                    &dir,
                    &goal,
                    reference.as_deref(),
                    out.answer.as_deref(),
                )
                .await;
                tracing::info!(task = %task.id, passed = said.passed, "judge verdict");
                if !said.passed {
                    out.passed = false;
                    out.failures.push(format!("judge: {}", said.reason));
                }
                out.judge = Some(said.reason);
            }
        }
        Ok(kept)
    }
}

/// What one run drives.
#[derive(Clone, Copy)]
struct Drive<'a> {
    harness: Harness,
    task: &'a Task,
    run_id: &'a RunId,
    phase: Phase,
    recipes: Option<&'a Path>,
}

/// Writes a results file, with local paths taken out. See [`redact`].
fn write_results(path: &Path, results: &Results) -> Result<(), AgentbenchError> {
    write_with(path, results, redact::paths)
}

fn write(path: &Path, value: &impl serde::Serialize) -> Result<(), AgentbenchError> {
    write_with(path, value, str::to_owned)
}

fn write_with(
    path: &Path,
    value: &impl serde::Serialize,
    finish: fn(&str) -> String,
) -> Result<(), AgentbenchError> {
    let io = |source| AgentbenchError::Io {
        path: path.to_owned(),
        source,
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| AgentbenchError::Runner(format!("cannot encode {}: {e}", path.display())))?;
    std::fs::write(path, finish(&text)).map_err(|source| AgentbenchError::Io {
        path: path.to_owned(),
        source,
    })
}
