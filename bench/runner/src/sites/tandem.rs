//! Visits each site in tandem, over MCP `execute`, on an app launched in the background.
//!
//! One app per mode, on a fresh temp profile whose settings turn blocking on or off.
//! Sites run one at a time in a new agent tab each: open and load, wait for the page to
//! settle, run the probe, close the tab. The app's log for that stretch gives the
//! console errors, blocked requests, crashes and hangs.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::list::Site;
use super::logscan;
use super::observe::{Mode, Observation, Probe};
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
}

/// Visits every site in `sites` with tandem, blocking on or off.
pub async fn visit(
    launch: &Launch<'_>,
    sites: &[Site],
) -> Result<Vec<Observation>, AgentbenchError> {
    let mode = if launch.blocking { Mode::On } else { Mode::Off };
    let settings = json!({ "blocking": { "ads_and_trackers": launch.blocking } }).to_string();
    let env = [(
        "RUST_LOG".to_owned(),
        "info,tandem::console=debug,tandem::adblock=trace".to_owned(),
    )];
    let seed = |profile: &Path| {
        let path = profile.join("settings.json");
        std::fs::write(&path, &settings).map_err(|source| AgentbenchError::Io { path, source })?;
        seed_widevine(profile);
        Ok(())
    };
    // Hidden, so the window never shows over the human's work. Agent tabs still
    // count as visible: the probe records `document.visibilityState` to show it.
    let app = App::launch_with(launch.app, &env, true, seed).await?;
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
    tokio::time::sleep(settle).await;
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

/// Where `just media-test` keeps the Widevine CDM it downloaded.
const CDM_CACHE: &str = "Library/Caches/tandem-media-test/WidevineCdm";

/// Copies a downloaded Widevine CDM into the app's CEF cache, beside `profile`, as
/// `scripts/check/media-test.sh` does. A fresh profile otherwise has none until
/// Chromium downloads it, which an everyday profile has long done, and which Chrome
/// ships inside its app. Best effort: without it, DRM sites report no Widevine.
fn seed_widevine(profile: &Path) {
    let Some(home) = std::env::var_os("HOME") else {
        return;
    };
    let cdm = Path::new(&home).join(CDM_CACHE);
    let Some(cef) = profile.parent().map(|dir| dir.join("cef")) else {
        return;
    };
    if !cdm.is_dir() || std::fs::create_dir_all(&cef).is_err() {
        tracing::info!("no Widevine CDM to seed. Run `just media-test --suite drm` once");
        return;
    }
    let copied = std::process::Command::new("cp")
        .arg("-R")
        .arg(&cdm)
        .arg(cef.join("WidevineCdm"))
        .status();
    if !copied.is_ok_and(|s| s.success()) {
        tracing::warn!("could not seed the Widevine CDM");
    }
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
