//! A run's figures from what it left on disk: the driver's stream and the app's log.
//!
//! A live run and a re-analysis go through [`measure`], so a better measurement can be
//! applied to old runs without calling the model. [`reanalyse`] does that for a whole
//! results file. It keeps each run's verdict, wall time and stop reason, and recomputes
//! the rest from the kept stream.

use std::path::{Path, PathBuf};

use super::calls;
use super::cost::{CostSplit, Rates};
use super::results::{Results, SCHEMA, TaskRun};
use super::transcript::Transcript;
use super::usage::{OutputSplit, Split};
use crate::error::AgentbenchError;

/// The driver's raw stream, in a run's folder.
pub const STREAM: &str = "stream.jsonl";

/// The app's log, in a run's folder.
pub const APP_LOG: &str = "app.log";

/// Fills `out` with what the transcript measured. `log` is the app's log, for code
/// mode's inside view. `base` is the driver's context with no tools.
pub fn measure(out: &mut TaskRun, t: &Transcript, log: Option<&str>, base: Option<u64>) {
    let (bytes, max) = t.snapshot_bytes();
    out.tokens_in = t.tokens_in;
    out.tokens_out = t.tokens_out;
    out.tool_calls = t.calls.len() as u32;
    out.steps = t.turns;
    out.snapshot_bytes = bytes;
    out.snapshot_bytes_max = max;
    out.tool_errors = t.errors();
    out.tools = t.calls.iter().map(|c| c.name.clone()).collect();
    out.answer = t.final_text.clone();
    out.cost_usd = t.cost_usd;
    out.usage = t.usage;
    out.output_split = OutputSplit::of(&t.turn_usage, t.usage.output, t.thinking);
    out.split = Split::of(&t.turn_usage, base, &out.output_split);
    out.cost_split = t
        .model
        .as_deref()
        .and_then(|model| CostSplit::of(&t.usage, model));
    let rates = out
        .cost_split
        .map(|split| Rates::of(&t.usage, &split))
        .unwrap_or_default();
    let logged = log.map(calls::logged).unwrap_or_default();
    out.calls = calls::of(t, &out.output_split, &rates, &logged);
    out.tool_count = t.tool_count;
    out.screenshots = t.screenshots();
    out.side_tokens = t.side_tokens;
    out.recipe_ran = t
        .calls
        .iter()
        .any(|c| c.name.ends_with("run_recipe") && c.error.is_none());
    out.turn_usage = t.turn_usage.clone();
}

/// Reads a kept stream into a transcript.
pub fn read_stream(path: &Path) -> Result<Transcript, AgentbenchError> {
    let text = std::fs::read_to_string(path).map_err(|source| AgentbenchError::Io {
        path: path.to_owned(),
        source,
    })?;
    let mut t = Transcript::default();
    for line in text.lines() {
        t.push_line(line);
    }
    Ok(t)
}

/// A run's folder under the suite's work folder, as the runner names it.
pub fn run_dir(work: &Path, run: &TaskRun) -> PathBuf {
    let suffix = run
        .phase
        .as_deref()
        .map(|p| format!("-{p}"))
        .unwrap_or_default();
    work.join(format!(
        "{}-{}-{}{suffix}",
        run.harness, run.task, run.attempt
    ))
}

/// Recomputes every run of `results` whose stream is kept under `work`, then the
/// summaries. Returns how many runs it redid.
pub fn reanalyse(results: &mut Results, work: &Path) -> usize {
    let mut redone = 0;
    for run in &mut results.runs {
        if run.skipped.is_some() {
            continue;
        }
        let dir = run_dir(work, run);
        let Ok(t) = read_stream(&dir.join(STREAM)) else {
            tracing::warn!(dir = %dir.display(), "no kept stream, run left as it was");
            continue;
        };
        let log = std::fs::read_to_string(dir.join(APP_LOG)).ok();
        // The verdict and the stop reason stay: a stalled run's stream does not say it.
        let answer = run.answer.clone();
        measure(run, &t, log.as_deref(), results.base_context);
        run.answer = answer;
        redone += 1;
    }
    results.schema = SCHEMA;
    results.summarise();
    redone
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reanalysis_redoes_kept_runs_and_leaves_the_rest() {
        let work =
            std::env::temp_dir().join(format!("agentbench-reanalyse-{}", std::process::id()));
        let kept = TaskRun {
            harness: "playwright".to_owned(),
            task: "read-shot".to_owned(),
            attempt: 1,
            passed: true,
            wall_ms: 1234,
            stop: Some("stalled".to_owned()),
            ..TaskRun::default()
        };
        let gone = TaskRun {
            task: "gone".to_owned(),
            tokens_in: 7,
            ..kept.clone()
        };
        let dir = run_dir(&work, &kept);
        assert!(dir.ends_with("playwright-read-shot-1"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(STREAM),
            include_str!("testdata/playwright-screenshot.jsonl"),
        )
        .unwrap();
        let mut results: Results =
            serde_json::from_value(serde_json::json!({"started": "x", "model": "m", "driver": "d",
                "build": "b", "machine": "m", "harnesses": [], "runs": [], "by_harness": {}, "by_tag": {}}))
            .unwrap();
        assert_eq!(results.schema, 0);
        results.runs = vec![kept, gone];
        assert_eq!(reanalyse(&mut results, &work), 1);
        let redone = &results.runs[0];
        assert!(redone.passed);
        assert_eq!(redone.wall_ms, 1234);
        assert_eq!(redone.stop.as_deref(), Some("stalled"));
        assert_eq!(redone.calls.len(), 3);
        assert_eq!(redone.usage.output, 182);
        assert!(redone.cost_split.is_some());
        assert_eq!(results.runs[1].tokens_in, 7);
        assert_eq!(results.schema, SCHEMA);
        assert_eq!(results.by_harness["playwright"].runs, 2);
        let _ = std::fs::remove_dir_all(&work);
    }
}
