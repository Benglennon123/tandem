//! The runner: every chosen task, through every chosen harness, under one driver.
//!
//! It serves the fixtures in process, makes a fresh run per task attempt, launches the
//! tandem app in the background when the harness needs it, drives the agent, then
//! evaluates the task's checks against what the server recorded. It reaches a browser
//! only through the harness's MCP tools.

pub mod app;
pub mod cost;
pub mod driver;
pub mod harness;
pub mod replay;
pub mod report;
pub mod results;
pub mod transcript;
pub mod usage;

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
use cost::CostSplit;
use driver::{Driver, Job};
use harness::{Harness, RunEnv};
use replay::Phase;
use results::{HarnessInfo, Results, TaskRun};
use usage::Split;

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

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let started = results::utc_stamp(now);
    let file = suite.out.join(format!("{started}.json"));
    let work = suite.out.join(&started);
    let base_context = suite.driver.baseline(&work.join("baseline")).await;
    tracing::info!(?base_context, "driver baseline measured");
    let mut results = Results {
        schema: results::SCHEMA,
        base_context,
        started: started.clone(),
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
        runs: Vec::new(),
        by_harness: Default::default(),
        by_tag: Default::default(),
    };

    for &harness in &suite.harnesses {
        for task in &suite.tasks {
            for attempt in 1..=suite.repeats {
                let ctx = Attempt {
                    suite: &suite,
                    state: &state,
                    origin: &origin,
                    work: &work,
                    base_context,
                };
                let runs = if suite.replay && harness.needs_app() {
                    let (first, kept) = ctx.run(harness, task, attempt, Phase::First, None).await;
                    let (second, _) = ctx
                        .run(harness, task, attempt, Phase::Replay, kept.as_deref())
                        .await;
                    vec![first, second]
                } else {
                    vec![ctx.run(harness, task, attempt, Phase::Only, None).await.0]
                };
                for run in runs {
                    tracing::info!(
                        harness = harness.name(), task = %task.id, attempt, phase = ?run.phase,
                        passed = run.passed, skipped = run.skipped.is_some(), steps = run.steps,
                        tokens = run.tokens_in + run.tokens_out, recipe_ran = run.recipe_ran,
                        failures = ?run.failures, "task run done"
                    );
                    results.runs.push(run);
                    results.summarise();
                    write(&file, &results)?;
                }
            }
        }
    }
    server.abort();
    tracing::info!(file = %file.display(), "results written");
    Ok(results)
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
        let suffix = phase.name().map(|p| format!("-{p}")).unwrap_or_default();
        let dir = self.work.join(format!(
            "{}-{}-{}{suffix}",
            harness.name(),
            task.id,
            out.attempt
        ));
        let workdir = dir.join("cwd");
        let scratch = dir.join("scratch");
        for d in [&workdir, &scratch] {
            std::fs::create_dir_all(d).map_err(|source| AgentbenchError::Io {
                path: d.clone(),
                source,
            })?;
        }

        let app = if harness.needs_app() {
            // upload_file reads only from allowed folders. The fixtures' files are one.
            let mut env = vec![(
                "TANDEM_UPLOAD_DIRS".to_owned(),
                self.state.files.display().to_string(),
            )];
            env.extend(harness.app_env());
            if phase.recipes() {
                env.push((tandem_recipes::FLAG.to_owned(), "1".to_owned()));
            }
            Some(App::launch(&self.suite.app, &env, recipes)?)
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

        let stream_log = dir.join("stream.jsonl");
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
            mcp_config: &mcp_config,
            allowed_tools: harness.allowed_tools(),
            max_turns: task.max_steps + 1,
            workdir: &workdir,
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
            let log = dir.join("app.log");
            if let Err(err) = app.quit(Some(&log)) {
                out.failures.push(err.to_string());
            }
        }
        let transcript = transcript?;

        let (bytes, max) = transcript.snapshot_bytes();
        out.tokens_in = transcript.tokens_in;
        out.tokens_out = transcript.tokens_out;
        out.tool_calls = transcript.calls.len() as u32;
        out.steps = transcript.turns;
        out.snapshot_bytes = bytes;
        out.snapshot_bytes_max = max;
        out.tool_errors = transcript.errors();
        out.tools = transcript.calls.iter().map(|c| c.name.clone()).collect();
        out.stop = transcript.stop.clone();
        out.answer = transcript.final_text.clone();
        out.cost_usd = transcript.cost_usd;
        out.usage = transcript.usage;
        out.split = Split::of(&transcript.turn_usage, self.base_context);
        out.cost_split = transcript
            .model
            .as_deref()
            .and_then(|model| CostSplit::of(&transcript.usage, model));
        out.tool_count = transcript.tool_count;
        out.screenshots = transcript.screenshots();
        out.side_tokens = transcript.side_tokens;
        out.recipe_ran = transcript
            .calls
            .iter()
            .any(|c| c.name.ends_with("run_recipe") && c.error.is_none());
        out.turn_usage = transcript.turn_usage;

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

fn write(path: &Path, value: &impl serde::Serialize) -> Result<(), AgentbenchError> {
    let io = |source| AgentbenchError::Io {
        path: path.to_owned(),
        source,
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| AgentbenchError::Runner(format!("cannot encode {}: {e}", path.display())))?;
    std::fs::write(path, text).map_err(|source| AgentbenchError::Io {
        path: path.to_owned(),
        source,
    })
}
