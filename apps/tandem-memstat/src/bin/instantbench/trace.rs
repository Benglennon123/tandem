//! An opt-in Chromium trace of each link click, with `--trace <dir>`, to see
//! where a click's time goes: input, activation, the new page's first frame.
//! It costs time of its own, so a traced run's numbers are not results.
//! `scripts/dev/activation-breakdown.py` reads the files.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use serde_json::{Value, json};
use tandem_memstat::cdp;
use tandem_memstat::ws::Socket;

/// What the trace records: input, navigation and prerender activation, the
/// main thread's tasks and the compositor's frames.
const CATEGORIES: &[&str] = &[
    "input",
    "navigation",
    "toplevel",
    "benchmark",
    "loading",
    "blink",
    "cc",
    "viz",
    "gpu",
    "devtools.timeline",
];

/// How long the browser gets to hand over the trace.
const END_WAIT: Duration = Duration::from_secs(20);

/// A trace running on the browser's own DevTools socket.
pub(crate) struct Tracer {
    socket: Socket,
}

impl Tracer {
    /// Starts tracing the whole browser on `port`.
    pub(crate) fn start(port: u16) -> anyhow::Result<Tracer> {
        let version: Value = serde_json::from_str(&cdp::get(port, "/json/version")?)?;
        let url = version["webSocketDebuggerUrl"]
            .as_str()
            .context("no browser socket")?;
        let path = url
            .split_once(&format!(":{port}"))
            .map(|(_, p)| p.to_owned())
            .context("odd browser socket")?;
        let mut tracer = Tracer {
            socket: Socket::connect(port, &path)?,
        };
        tracer.call(
            1,
            "Tracing.start",
            json!({
                "traceConfig": { "includedCategories": CATEGORIES, "excludedCategories": ["*"] },
                "transferMode": "ReportEvents",
            }),
        )?;
        Ok(tracer)
    }

    /// Ends the trace and writes its events to `path` as a JSON array.
    pub(crate) fn finish(mut self, path: &Path) -> anyhow::Result<()> {
        self.socket
            .send(&json!({ "id": 2, "method": "Tracing.end" }).to_string())?;
        let mut events: Vec<Value> = Vec::new();
        let deadline = Instant::now() + END_WAIT;
        while Instant::now() < deadline {
            let mut message: Value = serde_json::from_str(&self.socket.receive()?)?;
            match message["method"].as_str() {
                Some("Tracing.dataCollected") => {
                    if let Value::Array(batch) = message["params"]["value"].take() {
                        events.extend(batch);
                    }
                }
                Some("Tracing.tracingComplete") => {
                    std::fs::write(path, serde_json::to_vec(&events)?)?;
                    return Ok(());
                }
                _ => {}
            }
        }
        bail!("the trace never completed")
    }

    fn call(&mut self, id: u64, method: &str, params: Value) -> anyhow::Result<()> {
        self.socket
            .send(&json!({ "id": id, "method": method, "params": params }).to_string())?;
        loop {
            let reply: Value = serde_json::from_str(&self.socket.receive()?)?;
            if reply["id"].as_u64() == Some(id) {
                if let Some(error) = reply.get("error") {
                    bail!("{method}: {error}");
                }
                return Ok(());
            }
        }
    }
}
