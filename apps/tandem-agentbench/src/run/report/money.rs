//! Where the money went: the cost by kind of token, the output by what the model
//! wrote, the cost by call type, and inside code mode's `execute`, by API call.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::super::results::{Results, Summary, TaskRun, median};
use super::{dollars, thousands};

/// Appends the money sections for these harnesses.
pub(super) fn sections(out: &mut String, results: &Results, harnesses: &[&str]) {
    let done = |name: &str| -> Vec<&TaskRun> {
        results
            .runs
            .iter()
            .filter(|r| r.harness == name && r.skipped.is_none())
            .collect()
    };

    let _ = writeln!(
        out,
        "\n## Cost split\n\nEvery run's cost summed, by kind of token.\n\n| Harness | Total | Fresh input | Cache read | Cache write | Output |\n|---|---|---|---|---|---|"
    );
    for name in harnesses {
        let c = Summary::of(done(name)).tokens.cost_split;
        let total = c.total();
        let part = |usd: f64| format!("{} ({})", dollars(usd), share(usd, total));
        let _ = writeln!(
            out,
            "| {name} | {} | {} | {} | {} | {} |",
            dollars(total),
            part(c.fresh),
            part(c.cache_read),
            part(c.cache_write),
            part(c.output)
        );
    }

    let _ = writeln!(
        out,
        "\n## Output split\n\nEvery run's output tokens summed. Thinking is the driver's count where it gives one. Tool input and text split the rest by bytes, so they are estimates.\n\n| Harness | Output | Thinking | Tool input | Text |\n|---|---|---|---|---|"
    );
    for name in harnesses {
        let o = Summary::of(done(name)).tokens.output_split;
        let total = o.thinking + o.tool_input + o.text;
        let part = |n: u64| format!("{} ({})", thousands(n), share(n as f64, total as f64));
        let thinking = if o.thinking_reported {
            part(o.thinking)
        } else {
            "not reported".to_owned()
        };
        let _ = writeln!(
            out,
            "| {name} | {} | {thinking} | {} | {} |",
            thousands(total),
            part(o.tool_input),
            part(o.text)
        );
    }

    calls_table(out, harnesses, &done);
    execute_table(out, harnesses, &done);
}

/// The cost by call type, with what no call accounts for.
fn calls_table<'a>(out: &mut String, harnesses: &[&str], done: &dyn Fn(&str) -> Vec<&'a TaskRun>) {
    let _ = writeln!(
        out,
        "\n## By call type\n\nA call's result is priced as one cache write, then a read on each later turn. Its input is priced as output, then the same. Tokens are medians per call. `rest` is what no call accounts for: the fixed context on every turn, thinking and the final answer.\n\n| Harness | Call | Calls | Result bytes | Result tokens | Input tokens | Result $ | Input $ | Share of cost |\n|---|---|---|---|---|---|---|---|---|"
    );
    for name in harnesses {
        let runs = done(name);
        let total: f64 = runs
            .iter()
            .filter_map(|r| r.cost_split.map(|c| c.total()))
            .sum();
        let mut by: BTreeMap<&str, Vec<&super::super::calls::CallCost>> = BTreeMap::new();
        for c in runs.iter().flat_map(|r| &r.calls) {
            by.entry(c.name.as_str()).or_default().push(c);
        }
        let mut rows: Vec<_> = by.into_iter().collect();
        let usd = |calls: &[&super::super::calls::CallCost]| -> (f64, f64) {
            calls
                .iter()
                .fold((0.0, 0.0), |(r, i), c| (r + c.result_usd, i + c.input_usd))
        };
        rows.sort_by(|a, b| {
            let (ar, ai) = usd(&a.1);
            let (br, bi) = usd(&b.1);
            (br + bi).total_cmp(&(ar + ai))
        });
        let mut attributed = 0.0;
        for (call, calls) in &rows {
            let (result, input) = usd(calls);
            attributed += result + input;
            let m = |f: fn(&super::super::calls::CallCost) -> u64| {
                median(calls.iter().map(|c| f(c)).collect())
            };
            let _ = writeln!(
                out,
                "| {name} | `{call}` | {} | {} | {} | {} | {} | {} | {} |",
                calls.len(),
                thousands(m(|c| c.result_bytes as u64)),
                thousands(m(|c| c.result_tokens)),
                thousands(m(|c| c.input_tokens)),
                dollars(result),
                dollars(input),
                share(result + input, total)
            );
        }
        if total > 0.0 {
            let rest = (total - attributed).max(0.0);
            let _ = writeln!(
                out,
                "| {name} | rest |  |  |  |  |  |  | {} ({}) |",
                share(rest, total),
                dollars(rest)
            );
        }
    }
}

/// Inside code mode: which API calls produced the bytes `execute` sent the model.
fn execute_table<'a>(
    out: &mut String,
    harnesses: &[&str],
    done: &dyn Fn(&str) -> Vec<&'a TaskRun>,
) {
    #[derive(Default)]
    struct Op {
        calls: u64,
        returned: u64,
        sent: u64,
        usd: f64,
    }
    let mut rows = String::new();
    for name in harnesses {
        let mut ops: BTreeMap<&str, Op> = BTreeMap::new();
        let mut sent = 0;
        for c in done(name).iter().flat_map(|r| &r.calls) {
            for o in &c.ops {
                let op = ops.entry(o.op.as_str()).or_default();
                op.calls += u64::from(o.calls);
                op.returned += o.returned_bytes as u64;
                op.sent += o.result_bytes as u64;
                if c.result_bytes > 0 {
                    op.usd += c.result_usd * o.result_bytes as f64 / c.result_bytes as f64;
                }
                sent += o.result_bytes as u64;
            }
        }
        let mut ops: Vec<_> = ops.into_iter().collect();
        ops.sort_by_key(|a| std::cmp::Reverse(a.1.sent));
        for (op, o) in ops {
            let calls = if op == "other" {
                String::new()
            } else {
                o.calls.to_string()
            };
            let _ = writeln!(
                rows,
                "| {name} | `{op}` | {calls} | {} | {} | {} | {} |",
                thousands(o.returned),
                thousands(o.sent),
                share(o.sent as f64, sent as f64),
                dollars(o.usd)
            );
        }
    }
    if rows.is_empty() {
        return;
    }
    let _ = writeln!(
        out,
        "\n## Inside execute\n\nWhich API calls inside each code mode run produced the bytes of its result, from the app's log. A result string counts for the latest call that returned it, whole or line by line. `other` is what the script made itself, plus the JSON around it. Result $ splits each call's result cost by these bytes.\n\n| Harness | API call | Calls | Bytes to the script | Bytes to the model | Share | Result $ |\n|---|---|---|---|---|---|---|\n{rows}"
    );
}

/// `part` over `whole` as a whole percent.
fn share(part: f64, whole: f64) -> String {
    if whole <= 0.0 {
        return "0%".to_owned();
    }
    format!("{:.0}%", part / whole * 100.0)
}

#[cfg(test)]
mod tests {
    use super::super::super::calls::{CallCost, OpBytes};
    use super::super::super::cost::CostSplit;
    use super::*;

    #[test]
    fn shows_cost_split_calls_and_the_inside_of_execute() {
        let call = |name: &str, result_usd: f64, ops: Vec<OpBytes>| CallCost {
            name: name.to_owned(),
            result_bytes: 1000,
            result_tokens: 400,
            input_tokens: 100,
            result_usd,
            input_usd: 0.01,
            ops,
            ..CallCost::default()
        };
        let op = |op: &str, result_bytes: usize| OpBytes {
            op: op.to_owned(),
            calls: 1,
            returned_bytes: 5000,
            result_bytes,
        };
        let run = TaskRun {
            harness: "tandem-code".to_owned(),
            task: "chore-bulk".to_owned(),
            cost_usd: 0.1,
            cost_split: Some(CostSplit {
                fresh: 0.0,
                cache_read: 0.02,
                cache_write: 0.03,
                output: 0.05,
            }),
            calls: vec![
                call("execute", 0.03, vec![op("snapshot", 900), op("other", 100)]),
                call("screenshot", 0.0, vec![]),
            ],
            ..TaskRun::default()
        };
        let mut results: Results = serde_json::from_value(serde_json::json!({
            "started": "x", "model": "m", "driver": "d", "build": "b", "machine": "m",
            "harnesses": [], "runs": [], "by_harness": {}, "by_tag": {}}))
        .unwrap_or_else(|e| panic!("{e}"));
        results.runs = vec![run];
        let mut md = String::new();
        sections(&mut md, &results, &["tandem-code"]);
        assert!(md.contains(
            "| tandem-code | $0.100 | $0.000 (0%) | $0.020 (20%) | $0.030 (30%) | $0.050 (50%) |"
        ));
        assert!(md.contains(
            "| tandem-code | `execute` | 1 | 1.0k | 400 | 100 | $0.030 | $0.010 | 40% |"
        ));
        assert!(md.contains("| tandem-code | rest |  |  |  |  |  |  | 50% ($0.050) |"));
        assert!(md.contains("| tandem-code | `snapshot` | 1 | 5.0k | 900 | 90% | $0.027 |"));
        assert!(md.contains("| tandem-code | `other` |  | 5.0k | 100 | 10% | $0.003 |"));
        assert!(md.contains("not reported"));
    }
}
