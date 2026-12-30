//! Tier 1 of the quick benchmark: the size of what tandem's tools return, with no model.
//!
//! A fixed set of `execute` scripts in `size/` runs against the fixture pages of the
//! gap tasks, on a tandem app launched in the background. Each result's bytes, as the
//! model would read them, are compared with `size/budgets.toml`. The app's `code mode
//! bytes` events say which API call inside each script produced the bytes. Free, and
//! the same numbers every run. See `bench/docs/methodology.md`.

pub mod budget;
pub mod mcp;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::error::AgentbenchError;
use crate::run::app::{App, approvals_on};
use crate::run::calls::{self, BYTES_PER_TOKEN, OpBytes};
use crate::server::{self, AppState};
use crate::state::RunId;
use budget::{Script, Verdict};

/// The origin results are counted with. The fixture server's port changes per run, so
/// its origin is put back to the default port's before counting, and a run's length
/// never depends on the port.
const ORIGIN: &str = "http://127.0.0.1:8740";

/// The seed for the pages' `Math.random`, so a shuffled page lays out the same.
const SEED: u64 = 42;

/// The first number refs are renumbered from. Two digits, as on a small page.
const FIRST_REF: usize = 10;

/// One script's result.
#[derive(Debug, Clone)]
pub struct Measured {
    /// The script's name.
    pub name: String,
    /// Its task.
    pub task: String,
    /// The result's bytes, as the model would read them.
    pub bytes: usize,
    /// Which API calls produced those bytes, from the app's log. Empty if not logged.
    pub ops: Vec<OpBytes>,
    /// The result itself.
    pub text: String,
    /// How long the script took inside the app, in milliseconds. Not budgeted, since
    /// it varies run to run, but shown so a slow action shows up without a model.
    pub ms: u64,
}

impl Measured {
    /// Estimated tokens, at the runner's bytes per token for results no turn measured.
    pub fn tokens(&self) -> u64 {
        (self.bytes as f64 / BYTES_PER_TOKEN).round() as u64
    }
}

/// Runs every script in `dir` from the bundle at `app`: those about approvals on an app
/// that asks, the rest on one that does not. Each script gets its own fixture run, so
/// none sees another's changes. Results and the apps' logs go to `keep`. A script that
/// fails stops the run, unless `keep_errors`, which keeps its error as its result.
pub async fn measure(
    app: &Path,
    dir: &Path,
    keep: &Path,
    state: Arc<AppState>,
    keep_errors: bool,
) -> Result<Vec<Measured>, AgentbenchError> {
    let (asking, plain): (Vec<_>, Vec<_>) =
        budget::scripts(dir)?.into_iter().partition(|s| s.approvals);
    let listener = tokio::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
        .await
        .map_err(AgentbenchError::Server)?;
    let origin = format!(
        "http://{}",
        listener.local_addr().map_err(AgentbenchError::Server)?
    );
    let server = tokio::spawn(server::serve_on(listener, Arc::clone(&state)));
    std::fs::create_dir_all(keep).map_err(|source| AgentbenchError::Io {
        path: keep.to_owned(),
        source,
    })?;

    let group = Group {
        app,
        keep,
        origin: &origin,
        state: &state,
        keep_errors,
    };
    let mut out = group.run(&plain, "app.log", None).await?;
    let asks = Some(approvals_on());
    out.extend(group.run(&asking, "app-approvals.log", asks).await?);
    server.abort();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// What the scripts that share one app need.
struct Group<'a> {
    app: &'a Path,
    keep: &'a Path,
    origin: &'a str,
    state: &'a AppState,
    keep_errors: bool,
}

impl Group<'_> {
    /// Runs `scripts` on one fresh app, launched with `extra` set. Its log is kept as
    /// `log`. No scripts launch no app.
    async fn run(
        &self,
        scripts: &[Script],
        log: &str,
        extra: Option<(String, String)>,
    ) -> Result<Vec<Measured>, AgentbenchError> {
        if scripts.is_empty() {
            return Ok(Vec::new());
        }
        let mut env = vec![(
            "TANDEM_UPLOAD_DIRS".to_owned(),
            self.state.files.display().to_string(),
        )];
        env.extend(extra);
        let launched = App::launch(self.app, &env, None).await?;
        let mut client = mcp::Client::connect(self.app, &launched.socket()).await?;
        let mut out = Vec::new();
        for script in scripts {
            let started = std::time::Instant::now();
            let answer = run_one(&mut client, script, self.origin, self.state).await?;
            let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let text = canonical_refs(&answer.text.replace(self.origin, ORIGIN));
            if !self.keep_errors && (answer.is_error || text.starts_with("{\"error\"")) {
                return Err(AgentbenchError::Runner(format!(
                    "size script {} failed: {text}",
                    script.name
                )));
            }
            write(&self.keep.join(format!("{}.txt", script.name)), &text)?;
            tracing::info!(script = %script.name, bytes = text.len(), ms, "size script done");
            out.push(Measured {
                name: script.name.clone(),
                task: script.task.clone(),
                bytes: text.len(),
                ops: Vec::new(),
                text,
                ms,
            });
        }
        client.close().await;
        let log = self.keep.join(log);
        launched.shutdown(Some(&log)).await?;

        let logged = std::fs::read_to_string(&log)
            .map(|l| calls::logged(&l))
            .unwrap_or_default();
        let logged: Vec<_> = logged.into_iter().filter(|l| l.tool == "execute").collect();
        for (m, (script, l)) in out.iter_mut().zip(scripts.iter().zip(&logged)) {
            if l.code_bytes == script.code.len() {
                m.ops = l.ops.clone();
            }
        }
        Ok(out)
    }
}

async fn run_one(
    client: &mut mcp::Client,
    script: &Script,
    origin: &str,
    state: &AppState,
) -> Result<mcp::Answer, AgentbenchError> {
    let task = state.task(&script.task).ok_or_else(|| {
        AgentbenchError::Runner(format!(
            "size script {}: no task {}",
            script.name, script.task
        ))
    })?;
    let run = RunId::random();
    state.runs.with(&run, |r| {
        r.set("task", json!(task.id));
        r.set(server::files::SEED, json!(SEED));
    });
    let mut params = Map::new();
    params.insert(
        "url".to_owned(),
        Value::String(task.start_url(origin, &run)),
    );
    let answer = client.execute(&script.code, params).await;
    state.runs.remove(&run);
    answer
}

/// The report, and whether the check failed.
pub fn report(measured: &[Measured], budgets: &BTreeMap<String, usize>) -> (String, bool) {
    let mut out = String::new();
    let mut failed = false;
    let _ = writeln!(
        out,
        "{:<26} {:<15} {:>8} {:>8} {:>8} {:>7}  verdict",
        "script", "task", "bytes", "tokens", "budget", "ms"
    );
    let mut total = (0, 0);
    let mut ms = 0;
    for m in measured {
        let budget = budgets.get(&m.name).copied();
        let v = budget::verdict(m.bytes, budget);
        failed |= v.fails();
        total.0 += m.bytes;
        total.1 += budget.unwrap_or(0);
        ms += m.ms;
        let note = match v {
            Verdict::New => "no budget. Add one with --update".to_owned(),
            Verdict::Same => "same".to_owned(),
            Verdict::Within(b) => format!("grew {} bytes, within the margin", m.bytes - b),
            Verdict::Shrank(b) => format!(
                "shrank from {b} to {} ({}). Lower the budget with --update",
                m.bytes,
                change(m.bytes, b)
            ),
            Verdict::Grew(b) => format!(
                "FAIL: grew from {b} to {} ({}), past the {} byte margin",
                m.bytes,
                change(m.bytes, b),
                budget::margin(b)
            ),
        };
        let _ = writeln!(
            out,
            "{:<26} {:<15} {:>8} {:>8} {:>8} {:>7}  {note}",
            m.name,
            m.task,
            m.bytes,
            m.tokens(),
            budget.map_or_else(|| "-".to_owned(), |b| b.to_string()),
            m.ms,
        );
        let ops: Vec<String> = m
            .ops
            .iter()
            .filter(|o| o.result_bytes > 0)
            .map(|o| format!("{} {}", o.op, o.result_bytes))
            .collect();
        if !ops.is_empty() {
            let _ = writeln!(out, "{:<26} inside execute: {}", "", ops.join(", "));
        }
    }
    let tokens = (total.0 as f64 / BYTES_PER_TOKEN).round() as u64;
    let _ = writeln!(
        out,
        "{:<26} {:<15} {:>8} {:>8} {:>8} {:>7}",
        "total", "", total.0, tokens, total.1, ms
    );
    for name in budgets.keys() {
        if !measured.iter().any(|m| &m.name == name) {
            failed = true;
            let _ = writeln!(out, "FAIL: budget for {name}, which has no script");
        }
    }
    (out, failed)
}

/// Renumbers refs such as `e104` by first appearance, from `e10`. Chromium numbers
/// nodes by when it made them, which shifts by a few between launches, and a ref's
/// digits with it. Renumbered, a result's length depends only on what the page shows.
pub fn canonical_refs(text: &str) -> String {
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < text.len() {
        let opens = i > 0 && matches!(bytes[i - 1], b'=' | b'[' | b'"' | b'\'');
        if opens && bytes[i] == b'e' {
            let digits = bytes[i + 1..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            let end = i + 1 + digits;
            let closes = bytes
                .get(end)
                .is_none_or(|b| matches!(b, b']' | b'"' | b'\'' | b',' | b' ' | b')' | b'\\'));
            if digits > 0 && closes {
                let next = seen.len() + FIRST_REF;
                let n = *seen.entry(&text[i..end]).or_insert(next);
                let _ = write!(out, "e{n}");
                i = end;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap_or_default();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn change(now: usize, was: usize) -> String {
    let pct = (now as f64 - was as f64) / was.max(1) as f64 * 100.0;
    format!("{pct:+.1}%")
}

/// The budgets these results would set.
pub fn budgets_of(measured: &[Measured]) -> BTreeMap<String, usize> {
    measured.iter().map(|m| (m.name.clone(), m.bytes)).collect()
}

/// The crate's scripts folder.
pub fn default_dir() -> PathBuf {
    crate::bench_dir().join("size")
}

fn write(path: &Path, text: &str) -> Result<(), AgentbenchError> {
    std::fs::write(path, text).map_err(|source| AgentbenchError::Io {
        path: path.to_owned(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(name: &str, bytes: usize) -> Measured {
        Measured {
            name: name.to_owned(),
            task: "t".to_owned(),
            bytes,
            ops: vec![OpBytes {
                op: "snapshot".to_owned(),
                calls: 1,
                returned_bytes: bytes,
                result_bytes: bytes - 10,
            }],
            text: String::new(),
            ms: 5,
        }
    }

    #[test]
    fn refs_are_renumbered_by_first_appearance() {
        let text = r#"- button \"Go\" [ref=e104]\n- link [ref=e7] {"ref":"e104"} [e7] e5 free3"#;
        assert_eq!(
            canonical_refs(text),
            r#"- button \"Go\" [ref=e10]\n- link [ref=e11] {"ref":"e10"} [e11] e5 free3"#
        );
        assert_eq!(canonical_refs("héllo [ref=e3]"), "héllo [ref=e10]");
    }

    #[test]
    fn the_report_fails_on_growth_and_shows_a_shrink() {
        let budgets = BTreeMap::from([("a".to_owned(), 1000), ("b".to_owned(), 1000)]);
        let (text, failed) = report(&[m("a", 900), m("b", 1000)], &budgets);
        assert!(!failed, "{text}");
        assert!(text.contains("shrank from 1000 to 900 (-10.0%)"), "{text}");
        assert!(text.contains("inside execute: snapshot 890"), "{text}");
        let (text, failed) = report(&[m("a", 1100), m("b", 1000)], &budgets);
        assert!(failed);
        assert!(
            text.contains("FAIL: grew from 1000 to 1100 (+10.0%)"),
            "{text}"
        );
        let (_, failed) = report(&[m("a", 1000)], &budgets);
        assert!(failed, "a budget with no script fails");
    }
}
