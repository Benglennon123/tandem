//! Visits each site in tandem, over MCP `execute`, on an app launched in the background.
//!
//! One app per mode, on a fresh temp profile whose settings turn blocking on or off.
//! Sites run one at a time in a new agent tab each: open and load, wait until the page
//! is ready to read, run the probe, close the tab. The suite runs several apps at once
//! for speed, each with its own share of the sites. The app's log for that stretch gives the
//! console errors, blocked requests, crashes and hangs.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::list::Site;
use super::logscan;
use super::observe::{Check, Mode, Observation, Probe};
use crate::error::AgentbenchError;
use crate::run::app::App;
use crate::size::mcp::{Answer, Client};

/// Opens a tab and loads the site.
const OPEN: &str = r"
const tab = tandem.openTab();
let nav = null, error = null;
try {
  const r = tandem.navigate(tab, params.url);
  nav = { url: r.url, title: r.title, note: r.note || null };
} catch (e) { error = String((e && e.message) || e); }
return { tab, nav, error };
";

/// Runs the probe, counts the snapshot's lines and closes the tab.
fn probe_code() -> String {
    format!(
        r"
const probe = ({});
let page = null, error = null, lines = null;
try {{ page = tandem.evaluate(params.tab, probe, params.expect, params.opts); }}
catch (e) {{ error = String((e && e.message) || e); }}
try {{ lines = tandem.snapshot(params.tab).text.split('\n').length; }} catch (e) {{}}
try {{ tandem.closeTab(params.tab); }} catch (e) {{}}
return {{ page, error, lines }};
",
        super::PROBE.trim().trim_end_matches(';')
    )
}

/// Takes a site's step: clicks the download link and reads the file, or puts the
/// upload file in the file input.
const STEP: &str = r#"
try {
  if (params.step === "download") {
    const r = tandem.click(params.tab, { role: "link", name: "Download the file" });
    const d = (r.downloads || [])[0];
    if (!d) return { ok: false, detail: "no download reported" + (r.note ? ": " + r.note : "") };
    const text = tandem.readDownload(d.id).text;
    return { ok: text.includes(params.want), detail: d.name + ": " + text.slice(0, 40) };
  }
  tandem.uploadFile(params.tab, { name: "Pick a file" }, params.path);
  return { ok: true, detail: "file set" };
} catch (e) { return { ok: false, detail: String((e && e.message) || e) }; }
"#;

/// Takes one journey step in the page.
fn journey_code() -> String {
    format!(
        r"
const step = ({});
try {{ return tandem.evaluate(params.tab, step, params.action); }}
catch (e) {{ return {{ ok: false, detail: String((e && e.message) || e), url: null }}; }}
",
        super::JOURNEY.trim().trim_end_matches(';')
    )
}

/// Waits in the page until it is ready to read, `bench/sites/ready.js`.
fn ready_code() -> String {
    format!(
        r"
const ready = ({});
try {{ return tandem.evaluate(params.tab, ready, params.expect, params.max); }}
catch (e) {{ return null; }}
",
        super::READY.trim().trim_end_matches(';')
    )
}

/// Waits until the page in `tab` shows `expect` and its text holds still, at most
/// `max`. A page that cannot answer is read anyway, as after a fixed wait.
async fn wait_ready(
    client: &mut Client,
    tab: &str,
    expect: &[String],
    max: Duration,
) -> Result<(), AgentbenchError> {
    let max_ms = u64::try_from(max.as_millis()).unwrap_or(u64::MAX);
    let params = params(json!({ "tab": tab, "expect": expect, "max": max_ms }));
    result(client.execute(&ready_code(), params).await?)?;
    Ok(())
}

/// The page's address, or null while it cannot answer.
const WHERE: &str = r"
try { return tandem.evaluate(params.tab, () => location.href); } catch (e) { return null; }
";

/// How the app is set up for one mode.
pub struct Launch<'a> {
    /// The app bundle.
    pub app: &'a Path,
    /// Whether blocking is on.
    pub blocking: bool,
    /// How long to let each page settle after it loads.
    pub settle: Duration,
    /// Where to keep the app's log.
    pub keep_log: PathBuf,
    /// More variables for the app's environment.
    pub env: &'a [(String, String)],
    /// Tailor files to approve in the fresh profile.
    pub tailors: &'a [PathBuf],
}

/// Visits every site in `sites` with tandem, blocking on or off.
pub async fn visit(
    launch: &Launch<'_>,
    sites: &[Site],
) -> Result<Vec<Observation>, AgentbenchError> {
    let mode = if launch.blocking { Mode::On } else { Mode::Off };
    let settings = json!({ "blocking": { "ads_and_trackers": launch.blocking } }).to_string();
    let mut env = vec![
        (
            "RUST_LOG".to_owned(),
            "info,tandem::console=debug,tandem::adblock=trace".to_owned(),
        ),
        (
            "TANDEM_UPLOAD_DIRS".to_owned(),
            crate::bench_dir().join("files").display().to_string(),
        ),
    ];
    if !launch.tailors.is_empty() {
        // Tailors are behind their flag for now.
        env.push(("TANDEM_TAILORS".to_owned(), "1".to_owned()));
    }
    env.extend(launch.env.iter().cloned());
    let seed = |profile: &Path| {
        let path = profile.join("settings.json");
        std::fs::write(&path, &settings).map_err(|source| AgentbenchError::Io { path, source })?;
        super::tailor::seed(profile, launch.tailors)
    };
    // Agent tabs count as visible in the hidden app: the probe records
    // `document.visibilityState` to show it.
    let app = App::launch_with(launch.app, &env, seed).await?;
    let mut client = Client::connect(launch.app, &app.socket()).await?;
    let probe = probe_code();
    let mut out = Vec::new();
    for (i, site) in sites.iter().enumerate() {
        let from = log_len(&app.log());
        let obs = visit_one(&mut client, site, mode, &probe, launch.settle).await;
        let mut obs = match obs {
            Ok(obs) => obs,
            Err(err) => {
                let mut obs = Observation::new(&site.name, mode);
                obs.probe_error = Some(err.to_string());
                obs
            }
        };
        let facts = logscan::scan(&read_from(&app.log(), from));
        obs.console = facts.console;
        obs.blocked = facts.blocked;
        obs.crashed = facts.crashed;
        obs.hung = facts.hung;
        obs.asks = facts.asks;
        tracing::info!(
            site = %site.name,
            mode = mode.label(),
            n = i + 1,
            of = sites.len(),
            ms = obs.load_ms,
            read = obs.probe.is_some(),
            blocked = obs.blocked.len(),
            "site visited"
        );
        out.push(obs);
    }
    client.close().await;
    app.shutdown(Some(&launch.keep_log)).await?;
    Ok(out)
}

async fn visit_one(
    client: &mut Client,
    site: &Site,
    mode: Mode,
    probe: &str,
    settle: Duration,
) -> Result<Observation, AgentbenchError> {
    let mut obs = Observation::new(&site.name, mode);
    let started = Instant::now();
    let opened = result(
        client
            .execute(OPEN, params(json!({ "url": site.url })))
            .await?,
    )?;
    obs.load_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    obs.nav_error = opened
        .get("error")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let Some(tab) = opened.get("tab").and_then(Value::as_str) else {
        return Err(AgentbenchError::Runner("no tab opened".to_owned()));
    };
    wait_ready(client, tab, &site.expect, settle).await?;
    if let Some(step) = site.step {
        let path = crate::bench_dir()
            .join("files")
            .join(super::list::UPLOAD_FILE);
        let done = result(
            client
                .execute(
                    STEP,
                    params(json!({
                        "tab": tab,
                        "step": step,
                        "path": path,
                        "want": super::list::DOWNLOAD_TEXT,
                    })),
                )
                .await?,
        )?;
        obs.step = Some(serde_json::from_value(done).unwrap_or_else(|e| Check {
            ok: false,
            detail: format!("the step's answer: {e}"),
        }));
    }
    if !site.journey.is_empty() {
        obs.journey = journey(client, site, tab, settle).await?;
    }
    let opts = json!({ "media": site.media });
    let read = result(
        client
            .execute(
                probe,
                params(json!({ "tab": tab, "expect": site.expect, "opts": opts })),
            )
            .await?,
    )?;
    obs.probe_error = read.get("error").and_then(Value::as_str).map(str::to_owned);
    obs.snapshot_lines = read
        .get("lines")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok());
    if let Some(page) = read.get("page").filter(|p| p.is_object()) {
        let probe: Probe = serde_json::from_value(page.clone())
            .map_err(|e| AgentbenchError::Runner(format!("the probe's answer: {e}")))?;
        obs.probe = Some(probe);
    }
    Ok(obs)
}

/// Takes the site's journey, step by step, until one fails.
async fn journey(
    client: &mut Client,
    site: &Site,
    tab: &str,
    settle: Duration,
) -> Result<Vec<Check>, AgentbenchError> {
    let code = journey_code();
    let mut done = Vec::new();
    for action in &site.journey {
        let before = result(client.execute(WHERE, params(json!({ "tab": tab }))).await?)?;
        let answer = result(
            client
                .execute(&code, params(json!({ "tab": tab, "action": action })))
                .await?,
        )?;
        let mut check: Check = serde_json::from_value(answer).unwrap_or_else(|e| Check {
            ok: false,
            detail: format!("the step's answer: {e}"),
        });
        if action.click.is_some() || action.press.is_some() {
            wait_ready(client, tab, &[], settle).await?;
        }
        if action.navigates && check.ok {
            let mut after = Value::Null;
            for _ in 0..5 {
                after = result(client.execute(WHERE, params(json!({ "tab": tab }))).await?)?;
                if !after.is_null() {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            if after == before {
                check.ok = false;
                check.detail.push_str(", and the address stayed the same");
            }
        }
        let ok = check.ok;
        done.push(check);
        if !ok {
            break;
        }
    }
    Ok(done)
}

fn params(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// The `result` of an `execute` answer, or its error.
fn result(answer: Answer) -> Result<Value, AgentbenchError> {
    let value: Value = serde_json::from_str(&answer.text)
        .map_err(|_| AgentbenchError::Runner(format!("execute said: {}", clip(&answer.text))))?;
    if let Some(err) = value.get("error") {
        return Err(AgentbenchError::Runner(format!(
            "execute failed: {}",
            clip(&err.to_string())
        )));
    }
    Ok(value.get("result").cloned().unwrap_or(Value::Null))
}

fn clip(text: &str) -> String {
    text.chars().take(300).collect()
}

fn log_len(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |m| m.len())
}

/// The log from byte `from` on.
fn read_from(path: &Path, from: u64) -> String {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut text = String::new();
    if let Ok(mut file) = std::fs::File::open(path) {
        let mut bytes = Vec::new();
        if file.seek(SeekFrom::Start(from)).is_ok() && file.read_to_end(&mut bytes).is_ok() {
            text = String::from_utf8_lossy(&bytes).into_owned();
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_execute_answer_gives_its_result_or_its_error() {
        let ok = Answer {
            text: r#"{"logs":[],"result":{"tab":"t1"}}"#.to_owned(),
            is_error: false,
        };
        assert_eq!(result(ok).unwrap(), json!({"tab": "t1"}));
        let bad = Answer {
            text: r#"{"error":"navigate: timed out"}"#.to_owned(),
            is_error: true,
        };
        assert!(result(bad).unwrap_err().to_string().contains("timed out"));
    }

    #[test]
    fn the_journey_step_is_one_expression() {
        let code = journey_code();
        assert!(code.contains("const step = (// One step of a site journey"));
        assert!(code.contains("async (action) =>"));
    }

    #[test]
    fn the_probe_is_one_expression() {
        let code = probe_code();
        assert!(
            code.contains("const probe = (// The site suite"),
            "{}",
            &code[..80]
        );
        assert!(code.contains("async (expect, opts) =>"));
    }
}
