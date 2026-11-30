//! The runner stops the suite on a usage limit, keeps the runs done, and scores none
//! of the rest. The driver here is a fake `claude` that answers the first task, then
//! replies with a usage limit message kept from a real run.

#![allow(clippy::unwrap_used)] // Helpers below are test-only but not `#[test]` fns.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tandem_agentbench::run::{self, Suite, driver::Driver, harness::Harness, limit};
use tandem_agentbench::server::AppState;
use tandem_agentbench::task;

const OK: &str = r#"{"type":"result","subtype":"success","result":"answer: nothing","num_turns":1,"duration_ms":5,"total_cost_usd":0,"usage":{"input_tokens":10,"output_tokens":2}}"#;

fn fake_claude(dir: &std::path::Path) -> PathBuf {
    let limit = tandem_agentbench::bench_dir().join("runner/src/run/testdata/usage-limit.jsonl");
    std::fs::write(dir.join("ok.jsonl"), format!("{OK}\n")).unwrap();
    let script = format!(
        r#"#!/bin/sh
case "$*" in *--version*) echo "0.0.0 (fake)"; exit 0;; esac
case "$*" in *"Reply with the word ok."*) cat "{d}/ok.jsonl"; exit 0;; esac
n=$(cat "{d}/count" 2>/dev/null || echo 0)
echo $((n + 1)) > "{d}/count"
if [ "$n" -eq 0 ]; then cat "{d}/ok.jsonl"; else cat "{limit}"; fi
"#,
        d = dir.display(),
        limit = limit.display()
    );
    let path = dir.join("claude");
    std::fs::write(&path, script).unwrap();
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[tokio::test]
async fn a_usage_limit_stops_the_suite_and_keeps_the_runs_done() {
    let dir = tempfile::tempdir().unwrap();
    let claude = fake_claude(dir.path());
    let all = task::load_dir(&tandem_agentbench::bench_dir().join("tasks")).unwrap();
    let chosen: Vec<_> = all
        .iter()
        .filter(|t| ["nav-links", "form-text", "read-table"].contains(&t.id.as_str()))
        .cloned()
        .collect();
    assert_eq!(chosen.len(), 3);
    let suite = Suite {
        // Needs no app, and the fake driver never starts its MCP server.
        harnesses: vec![Harness::Playwright],
        tasks: chosen,
        repeats: 2,
        driver: Driver {
            claude,
            model: None,
            timeout: Duration::from_secs(30),
        },
        app: dir.path().join("no.app"),
        out: dir.path().join("out"),
        build: "test".to_owned(),
        replay: false,
        order: None,
        resume: None,
        protocol: None,
    };
    let results = run::run_suite(suite, Arc::new(AppState::from_bench(all)))
        .await
        .unwrap();

    assert_eq!(
        results.runs.len(),
        1,
        "only the run before the limit counts"
    );
    assert_ne!(results.runs[0].stop.as_deref(), Some(limit::STOP));
    let stopped = results.stopped.as_deref().unwrap_or_default();
    assert!(stopped.contains("5-hour limit"), "{stopped}");

    let file = std::fs::read_dir(dir.path().join("out"))
        .unwrap()
        .filter_map(Result::ok)
        .find(|e| e.path().extension().is_some_and(|x| x == "json"))
        .unwrap()
        .path();
    let kept: run::results::Results =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    assert_eq!(kept.runs.len(), 1);
    assert_eq!(kept.stopped, results.stopped);
}
