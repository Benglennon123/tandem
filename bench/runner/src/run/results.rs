//! A suite's results: one record per task run, and medians by harness and tag.
//!
//! The file goes to `target/agentbench/<time>.json`. It is rewritten after every run,
//! so a suite stopped halfway keeps what it measured.
//!
//! Schema 2 added where the tokens go: per-turn usage, the fixed context against the
//! history, screenshots and the cost split. Every schema 1 field kept its name and
//! meaning, so a reader of schema 1 files reads schema 2 ones. A file without
//! `schema` is schema 1 and has none of the new fields.
//!
//! Schema 3 added each call with its tokens and cost (`calls`), code mode's inside view
//! (`calls[].ops`), the output split (`output_split`), and a tool result estimate that
//! no longer counts part of each script. Older files load with the new fields empty,
//! and `reanalyse` fills them from the kept streams.
//!
//! Schema 4 added `protocol`: the release protocol a release run ran under. Other runs
//! have none.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::calls::CallCost;
use super::cost::CostSplit;
use super::usage::{OutputSplit, Split, Turn, Usage};

/// The results file's schema. See the module doc.
pub const SCHEMA: u32 = 4;

/// One task run.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskRun {
    /// The task ID.
    pub task: String,
    /// The task's tags.
    pub tags: Vec<String>,
    /// The harness's name.
    pub harness: String,
    /// Which repeat this is, from 1.
    pub attempt: u32,
    /// `first` or `replay` in a replay pair. None for a plain run.
    pub phase: Option<String>,
    /// Recipes the run left saved, in a first run.
    pub recipes_saved: usize,
    /// Whether a `run_recipe` call returned without an error.
    pub recipe_ran: bool,
    /// The fixture server's run ID.
    pub run: String,
    /// Whether every check passed.
    pub passed: bool,
    /// Why the run was skipped, if it was. A skipped run is neither passed nor failed.
    pub skipped: Option<String>,
    /// Why each failing check failed, or what went wrong around the agent.
    pub failures: Vec<String>,
    /// Input tokens, counting cache reads and writes.
    pub tokens_in: u64,
    /// Output tokens.
    pub tokens_out: u64,
    /// Tool calls.
    pub tool_calls: u32,
    /// Agent turns.
    pub steps: u32,
    /// Wall time, from launch to verdict.
    pub wall_ms: u64,
    /// Bytes of every tool result. See `Transcript::snapshot_bytes`.
    pub snapshot_bytes: usize,
    /// The largest tool result.
    pub snapshot_bytes_max: usize,
    /// Tool errors by kind.
    pub tool_errors: BTreeMap<String, u32>,
    /// What the scripted human did.
    pub human_steps: u32,
    /// The tool names in call order.
    pub tools: Vec<String>,
    /// Why the driver stopped.
    pub stop: Option<String>,
    /// The agent's final text.
    pub answer: Option<String>,
    /// The judge's reasons, for a task with a `judge` check.
    pub judge: Option<String>,
    /// The page the run ended on, below the run's base.
    pub final_url: Option<String>,
    /// What the run cost by the driver's price list.
    pub cost_usd: f64,
    /// The main model's tokens by kind. `tokens_in` is its `fresh`, `cache_read` and
    /// `cache_write` together.
    pub usage: Usage,
    /// Each model call's usage, in order.
    pub turn_usage: Vec<Turn>,
    /// The input split into fixed context and history.
    pub split: Split,
    /// The main model's cost by kind of token, or `None` for a model without prices.
    pub cost_split: Option<CostSplit>,
    /// Tools the driver offered the model.
    pub tool_count: usize,
    /// Images among the tool results, such as screenshots.
    pub screenshots: u32,
    /// Tokens the driver spent on other models, outside `usage` and `cost_split`.
    pub side_tokens: u64,
    /// Each tool call with its tokens and cost, in order.
    pub calls: Vec<CallCost>,
    /// The output by what the model wrote.
    pub output_split: OutputSplit,
}

/// Where a group of runs' tokens went: medians per run, and the cost summed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TokenSummary {
    /// Median uncached input tokens.
    pub median_fresh: u64,
    /// Median cache read tokens.
    pub median_cache_read: u64,
    /// Median cache write tokens.
    pub median_cache_write: u64,
    /// Median output tokens.
    pub median_output: u64,
    /// Median first-turn input: system prompt, tool definitions and task.
    pub median_fixed_context: u64,
    /// Median tool definition tokens, or `None` when no run measured them.
    pub median_tool_def_tokens: Option<u64>,
    /// Median input re-sent as history: earlier replies and tool results.
    pub median_history_tokens: u64,
    /// Median estimated tokens the tool results added, each counted once.
    pub median_tool_result_tokens: u64,
    /// Median input plus output per turn.
    pub median_tokens_per_turn: u64,
    /// Median share of input that was the fixed context, from 0 to 1.
    pub median_fixed_share: f64,
    /// Median screenshots per run.
    pub median_screenshots: u64,
    /// Median cost per run by the driver's price list.
    pub median_cost_usd: f64,
    /// The cost of every run with prices, summed by kind of token.
    pub cost_split: CostSplit,
    /// The output of every run, summed by what the model wrote.
    pub output_split: OutputSplit,
}

impl TokenSummary {
    fn of(done: &[&TaskRun]) -> Self {
        let m = |f: fn(&TaskRun) -> u64| median(done.iter().map(|r| f(r)).collect());
        let defs: Vec<u64> = done
            .iter()
            .filter_map(|r| r.split.tool_def_tokens)
            .collect();
        let mut cost_split = CostSplit::default();
        for split in done.iter().filter_map(|r| r.cost_split.as_ref()) {
            cost_split.add(split);
        }
        let mut output_split = OutputSplit::default();
        for r in done {
            output_split.add(&r.output_split);
        }
        Self {
            median_fresh: m(|r| r.usage.fresh),
            median_cache_read: m(|r| r.usage.cache_read),
            median_cache_write: m(|r| r.usage.cache_write),
            median_output: m(|r| r.usage.output),
            median_fixed_context: m(|r| r.split.fixed_context),
            median_tool_def_tokens: (!defs.is_empty()).then(|| median(defs)),
            median_history_tokens: m(|r| r.split.history_tokens),
            median_tool_result_tokens: m(|r| r.split.tool_result_tokens),
            median_tokens_per_turn: m(|r| r.split.tokens_per_turn),
            median_fixed_share: median_f64(done.iter().map(|r| r.split.fixed_share).collect()),
            median_screenshots: m(|r| u64::from(r.screenshots)),
            median_cost_usd: median_f64(done.iter().map(|r| r.cost_usd).collect()),
            cost_split,
            output_split,
        }
    }
}

impl TaskRun {
    /// The group it is summed in: the harness, plus the phase of a replay pair.
    pub fn group(&self) -> String {
        match &self.phase {
            Some(phase) => format!("{}/{phase}", self.harness),
            None => self.harness.clone(),
        }
    }
}

/// Pass rate and medians for a group of runs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Summary {
    /// Runs that were not skipped.
    pub runs: usize,
    /// Runs that passed.
    pub passed: usize,
    /// Skipped runs.
    pub skipped: usize,
    /// `passed / runs`, or 0.
    pub pass_rate: f64,
    /// Median input plus output tokens.
    pub median_tokens: u64,
    /// Median agent turns.
    pub median_steps: u64,
    /// Median tool result bytes.
    pub median_snapshot_bytes: u64,
    /// Median wall time.
    pub median_wall_ms: u64,
    /// Where the tokens went.
    pub tokens: TokenSummary,
}

impl Summary {
    /// Summarises these runs. Medians count only runs that were not skipped.
    pub fn of<'a>(runs: impl IntoIterator<Item = &'a TaskRun>) -> Self {
        let all: Vec<&TaskRun> = runs.into_iter().collect();
        let done: Vec<&TaskRun> = all
            .iter()
            .copied()
            .filter(|r| r.skipped.is_none())
            .collect();
        let passed = done.iter().filter(|r| r.passed).count();
        let median_of = |f: fn(&TaskRun) -> u64| median(done.iter().map(|r| f(r)).collect());
        Self {
            runs: done.len(),
            passed,
            skipped: all.len() - done.len(),
            pass_rate: if done.is_empty() {
                0.0
            } else {
                passed as f64 / done.len() as f64
            },
            median_tokens: median_of(|r| r.tokens_in + r.tokens_out),
            median_steps: median_of(|r| u64::from(r.steps)),
            median_snapshot_bytes: median_of(|r| r.snapshot_bytes as u64),
            median_wall_ms: median_of(|r| r.wall_ms),
            tokens: TokenSummary::of(&done),
        }
    }
}

/// The median, taking the lower middle for an even count. 0 when empty.
pub fn median(mut values: Vec<u64>) -> u64 {
    values.sort_unstable();
    match values.len() {
        0 => 0,
        n => values[(n - 1) / 2],
    }
}

/// The median of floats, taking the lower middle. 0 when empty.
pub fn median_f64(mut values: Vec<f64>) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    match values.len() {
        0 => 0.0,
        n => values[(n - 1) / 2],
    }
}

/// A harness and its version.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HarnessInfo {
    /// The harness's name.
    pub name: String,
    /// Its version.
    pub version: String,
}

/// The whole results file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Results {
    /// The file's schema, [`SCHEMA`].
    #[serde(default)]
    pub schema: u32,
    /// When the suite started, UTC, as `YYYYMMDDTHHMMSSZ`.
    pub started: String,
    /// The model asked for, or the driver's default.
    pub model: String,
    /// The driver and its version.
    pub driver: String,
    /// The repo's commit, with `-dirty` for local changes.
    pub build: String,
    /// The OS and CPU.
    pub machine: String,
    /// The harnesses and their versions.
    pub harnesses: Vec<HarnessInfo>,
    /// The driver's own first-turn input with no tools: its system prompt and a task.
    /// Each run's tool definitions are its fixed context less this. `None` when the
    /// baseline run failed.
    pub base_context: Option<u64>,
    /// Why the suite stopped early, such as the driver's usage limit message. `None`
    /// when every chosen run ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
    /// The release protocol the run ran under, for a release run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<super::release::Protocol>,
    /// Every task run, in order.
    pub runs: Vec<TaskRun>,
    /// Per harness, with `/first` or `/replay` for the runs of replay pairs.
    pub by_harness: BTreeMap<String, Summary>,
    /// Per harness, then per tag.
    pub by_tag: BTreeMap<String, BTreeMap<String, Summary>>,
}

impl Results {
    /// Recomputes the summaries from the runs.
    pub fn summarise(&mut self) {
        self.by_harness.clear();
        self.by_tag.clear();
        let harnesses: std::collections::BTreeSet<String> =
            self.runs.iter().map(TaskRun::group).collect();
        for harness in harnesses {
            let mine: Vec<&TaskRun> = self.runs.iter().filter(|r| r.group() == harness).collect();
            self.by_harness
                .insert(harness.to_owned(), Summary::of(mine.iter().copied()));
            let mut tags: Vec<&str> = mine
                .iter()
                .flat_map(|r| r.tags.iter().map(String::as_str))
                .collect();
            tags.sort_unstable();
            tags.dedup();
            let per_tag = tags
                .into_iter()
                .map(|tag| {
                    let tagged = mine
                        .iter()
                        .copied()
                        .filter(|r| r.tags.iter().any(|t| t == tag));
                    (tag.to_owned(), Summary::of(tagged))
                })
                .collect();
            self.by_tag.insert(harness.to_owned(), per_tag);
        }
    }
}

/// Seconds since the Unix epoch as `YYYYMMDDTHHMMSSZ`.
pub fn utc_stamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(harness: &str, tags: &[&str], passed: bool, tokens: u64) -> TaskRun {
        TaskRun {
            harness: harness.to_owned(),
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            passed,
            tokens_in: tokens,
            steps: 2,
            ..TaskRun::default()
        }
    }

    #[test]
    fn summaries_skip_skipped_runs() {
        let mut skipped = run("tandem", &["human"], false, 999);
        skipped.skipped = Some("no human channel".to_owned());
        let runs = [
            run("tandem", &["nav"], true, 10),
            run("tandem", &["nav"], false, 30),
            skipped,
        ];
        let s = Summary::of(&runs);
        assert_eq!((s.runs, s.passed, s.skipped), (2, 1, 1));
        assert_eq!(s.pass_rate, 0.5);
        assert_eq!(s.median_tokens, 10);
    }

    #[test]
    fn groups_by_harness_and_tag() {
        let mut results = Results {
            schema: SCHEMA,
            base_context: None,
            started: String::new(),
            model: String::new(),
            driver: String::new(),
            build: String::new(),
            machine: String::new(),
            harnesses: Vec::new(),
            stopped: None,
            protocol: None,
            runs: vec![
                run("tandem", &["nav"], false, 1),
                run("playwright", &["nav", "forms"], true, 1),
            ],
            by_harness: BTreeMap::new(),
            by_tag: BTreeMap::new(),
        };
        results.summarise();
        assert_eq!(results.by_harness["playwright"].passed, 1);
        assert_eq!(results.by_harness["tandem"].passed, 0);
        assert_eq!(results.by_tag["playwright"]["forms"].runs, 1);

        let mut replay = run("tandem", &["forms"], true, 5);
        replay.phase = Some("replay".to_owned());
        results.runs.push(replay);
        results.summarise();
        assert_eq!(results.by_harness["tandem/replay"].median_tokens, 5);
        assert_eq!(results.by_harness["tandem"].runs, 1);
    }

    #[test]
    fn token_summaries_take_medians_and_sum_cost() {
        let mut a = run("tandem", &["read"], true, 0);
        a.usage.cache_read = 100;
        a.split.tool_def_tokens = Some(900);
        a.split.fixed_share = 0.8;
        a.cost_split = Some(CostSplit {
            output: 0.5,
            ..CostSplit::default()
        });
        let mut b = run("tandem", &["read"], true, 0);
        b.usage.cache_read = 300;
        b.split.fixed_share = 0.4;
        b.cost_split = a.cost_split;
        let t = Summary::of([&a, &b]).tokens;
        assert_eq!(t.median_cache_read, 100);
        assert_eq!(t.median_tool_def_tokens, Some(900));
        assert_eq!(t.median_fixed_share, 0.4);
        assert_eq!(t.cost_split.output, 1.0);
        assert_eq!(Summary::of([]).tokens.median_tool_def_tokens, None);
    }

    #[test]
    fn medians_and_stamps() {
        assert_eq!(median(vec![]), 0);
        assert_eq!(median(vec![5, 1, 3]), 3);
        assert_eq!(median(vec![4, 1, 3, 2]), 2);
        assert_eq!(utc_stamp(0), "19700101T000000Z");
        assert_eq!(utc_stamp(1_000_000_000), "20010909T014640Z");
    }
}
