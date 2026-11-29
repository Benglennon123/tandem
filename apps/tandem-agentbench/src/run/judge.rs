//! The `judge` check: a model decides whether a run on the live web did its task.
//!
//! Live sites keep no server record, and their answers change, so public benchmarks on
//! them, such as WebVoyager and Online-Mind2Web, are scored by a model. The judge reads
//! the task, the benchmark's reference answer if any, each tool call's input and the text
//! it returned, and the agent's reply, from the run's kept `stream.jsonl`. It sees no
//! screenshots, so it is close to those benchmarks' judges but not the same. Its verdict
//! and reason are kept with the run.

use std::path::Path;

use serde_json::Value;

use super::driver::{Driver, Job};

/// The model every judge call uses, whatever model ran the task, so verdicts compare.
pub const JUDGE_MODEL: &str = "claude-sonnet-5-5";

/// The most bytes of one tool input or result the judge reads.
const PER_PART: usize = 1_500;
/// The most bytes of trajectory the judge reads. Steps past it are dropped from the
/// middle, so the start and the end stay.
const TOTAL: usize = 40_000;

/// The judge's system prompt.
pub const SYSTEM_PROMPT: &str = "You judge whether a web agent completed a task on the \
live web. You get the task, possibly a reference answer, every action the agent took with \
what its tools returned, and its final reply. Pass the run only if every requirement of \
the task is met, and the tool results show it, not only the reply. A reference answer came \
from an earlier visit and sites change, so a different but well supported answer can pass. \
A run that was blocked by a sign in, a captcha or an error and did not finish fails. A \
run that made up facts fails. Reply with two or three sentences of reasons, then a last \
line `verdict: PASS` or `verdict: FAIL`.";

/// The judge's verdict on one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    /// Whether the run did the task.
    pub passed: bool,
    /// The judge's reasons.
    pub reason: String,
}

/// The run's steps as the judge reads them, from a driver stream.
pub fn trajectory(stream: &str) -> String {
    let mut steps = Vec::new();
    for line in stream.lines() {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(content) = event.pointer("/message/content").and_then(Value::as_array) else {
            continue;
        };
        for part in content {
            match part.get("type").and_then(Value::as_str) {
                Some("tool_use") => {
                    let name = part.get("name").and_then(Value::as_str).unwrap_or("tool");
                    let input = part.get("input").map(input_text).unwrap_or_default();
                    steps.push(format!(
                        "Action {}: {name}\n{}",
                        steps.len() / 2 + 1,
                        cut(&input)
                    ));
                }
                Some("tool_result") => {
                    let text = part.get("content").map(result_text).unwrap_or_default();
                    steps.push(format!("Result:\n{}", cut(&text)));
                }
                _ => {}
            }
        }
    }
    fit(steps)
}

/// The prompt for one judge call.
pub fn prompt(
    goal: &str,
    reference: Option<&str>,
    trajectory: &str,
    answer: Option<&str>,
) -> String {
    let mut out = format!("Task: {goal}\n\n");
    if let Some(reference) = reference {
        out.push_str(&format!("Reference answer: {reference}\n\n"));
    }
    out.push_str("The agent's actions and what they returned:\n\n");
    out.push_str(if trajectory.is_empty() {
        "(no actions)"
    } else {
        trajectory
    });
    out.push_str("\n\nThe agent's final reply:\n");
    out.push_str(answer.unwrap_or("(no reply)"));
    out
}

/// Reads the verdict from the judge's reply: its last `verdict:` line.
pub fn parse(reply: &str) -> Option<Verdict> {
    let lower = reply.to_lowercase();
    let at = lower.rfind("verdict:")?;
    let word = lower[at + "verdict:".len()..].trim_start();
    let passed = if word.starts_with("pass") {
        true
    } else if word.starts_with("fail") {
        false
    } else {
        return None;
    };
    Some(Verdict {
        passed,
        reason: reply[..at].trim().to_owned(),
    })
}

/// Asks the judge about one run, whose files sit in `dir`. A judge that gives no verdict
/// fails the run, with the reason saying so.
pub async fn judge(
    driver: &Driver,
    dir: &Path,
    goal: &str,
    reference: Option<&str>,
    answer: Option<&str>,
) -> Verdict {
    let stream = std::fs::read_to_string(dir.join(super::analyse::STREAM)).unwrap_or_default();
    let judge_dir = dir.join("judge");
    let workdir = judge_dir.join("cwd");
    let config = judge_dir.join("mcp.json");
    let ready = std::fs::create_dir_all(&workdir)
        .and_then(|()| std::fs::write(&config, r#"{"mcpServers":{}}"#));
    if let Err(err) = ready {
        return no_verdict(format!("cannot set up the judge: {err}"));
    }
    let log = judge_dir.join("stream.jsonl");
    let job = Job {
        prompt: prompt(goal, reference, &trajectory(&stream), answer),
        system_prompt: SYSTEM_PROMPT,
        mcp_config: &config,
        allowed_tools: String::new(),
        max_turns: 1,
        workdir: &workdir,
        stream_log: Some(&log),
    };
    let driver = Driver {
        model: Some(JUDGE_MODEL.to_owned()),
        ..driver.clone()
    };
    match driver.run(&job, |_| {}).await {
        Ok(t) => match t.final_text.as_deref().and_then(parse) {
            Some(verdict) => verdict,
            None => no_verdict(format!("the judge gave no verdict: {:?}", t.final_text)),
        },
        Err(err) => no_verdict(format!("the judge failed: {err}")),
    }
}

fn no_verdict(reason: String) -> Verdict {
    Verdict {
        passed: false,
        reason,
    }
}

fn input_text(input: &Value) -> String {
    // tandem's and browser-use's scripts read best as code, not as escaped JSON.
    match input.as_object() {
        Some(map) if map.len() == 1 => match map.values().next() {
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
            None => String::new(),
        },
        _ => input.to_string(),
    }
}

fn result_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .map(|p| match p.get("type").and_then(Value::as_str) {
                Some("text") => p
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                Some("image") => "[screenshot]".to_owned(),
                _ => String::new(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        other => other.to_string(),
    }
}

fn cut(text: &str) -> String {
    if text.len() <= PER_PART {
        return text.to_owned();
    }
    let mut end = PER_PART;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n[{} more bytes cut]", &text[..end], text.len() - end)
}

fn fit(steps: Vec<String>) -> String {
    let total: usize = steps.iter().map(|s| s.len() + 2).sum();
    if total <= TOTAL {
        return steps.join("\n\n");
    }
    // Keep the start and the end, where the task is set up and finished.
    let (mut head, mut tail, mut used) = (Vec::new(), Vec::new(), 0);
    let (mut i, mut j) = (0, steps.len());
    while i < j {
        let take_head = head.len() <= tail.len();
        let step = if take_head { &steps[i] } else { &steps[j - 1] };
        if used + step.len() + 2 > TOTAL {
            break;
        }
        used += step.len() + 2;
        if take_head {
            head.push(step.clone());
            i += 1;
        } else {
            tail.push(step.clone());
            j -= 1;
        }
    }
    tail.reverse();
    let mut out = head.join("\n\n");
    out.push_str(&format!("\n\n[{} steps cut from the middle]\n\n", j - i));
    out.push_str(&tail.join("\n\n"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_last_verdict_line() {
        let v = parse("It found the recipe.\nverdict: PASS").unwrap();
        assert!(v.passed);
        assert_eq!(v.reason, "It found the recipe.");
        let v = parse("verdict: pass at first glance, but no.\nVerdict: FAIL").unwrap();
        assert!(!v.passed);
        assert!(parse("I am not sure.").is_none());
        assert!(parse("verdict: maybe").is_none());
    }

    #[test]
    fn trajectory_pairs_actions_with_results() {
        let stream = [
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__tandem__execute","input":{"code":"tandem.openTab()"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":[{"type":"text","text":"{\"tab\":1}"},{"type":"image"}]}]}}"#,
            "not json",
        ]
        .join("\n");
        let t = trajectory(&stream);
        assert_eq!(
            t,
            "Action 1: mcp__tandem__execute\ntandem.openTab()\n\nResult:\n{\"tab\":1}\n[screenshot]"
        );
    }

    #[test]
    fn long_parts_and_runs_are_cut() {
        let long = "x".repeat(PER_PART + 10);
        assert!(cut(&long).ends_with("[10 more bytes cut]"));
        let steps: Vec<String> = (0..100)
            .map(|i| format!("{i}:{}", "y".repeat(1_000)))
            .collect();
        let out = fit(steps);
        assert!(out.len() <= TOTAL + 100);
        assert!(out.starts_with("0:"));
        assert!(out.contains("steps cut from the middle"));
        assert!(
            out.trim_end()
                .split("\n\n")
                .last()
                .unwrap()
                .starts_with("99:")
        );
    }

    #[test]
    fn prompt_names_the_reference_only_when_there_is_one() {
        let with = prompt("Find it.", Some("42"), "", Some("answer: 42"));
        assert!(with.contains("Reference answer: 42"));
        assert!(with.contains("(no actions)"));
        assert!(!prompt("Find it.", None, "a", None).contains("Reference"));
    }
}
