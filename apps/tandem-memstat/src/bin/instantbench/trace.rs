//! An opt-in Chromium trace of the whole browser. The link phase writes one
//! per click with `--trace <dir>`, to see where a click's time goes: input,
//! activation, the new page's first frame. `scripts/dev/activation-breakdown.py`
//! reads the files. The open benchmark reads each visit's in memory, see
//! `open/breakdown.rs`. Tracing costs time of its own, so a traced run's
//! numbers are not results.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::bail;
use serde_json::{Value, json};
use tandem_memstat::cdp;
use tandem_memstat::ws::Socket;

/// What a link click's trace records: input, navigation and prerender
/// activation, the main thread's tasks and the compositor's frames.
pub(crate) const CLICK_CATEGORIES: &[&str] = &[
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
    /// Starts tracing the whole browser on `port`, recording `categories`.
    pub(crate) fn start(port: u16, categories: &[&str]) -> anyhow::Result<Tracer> {
        let mut tracer = Tracer {
            socket: cdp::browser(port)?,
        };
        tracer.call(
            1,
            "Tracing.start",
            json!({
                "traceConfig": { "includedCategories": categories, "excludedCategories": ["*"] },
                "transferMode": "ReportEvents",
            }),
        )?;
        Ok(tracer)
    }

    /// Ends the trace and writes its events to `path` as a JSON array.
    pub(crate) fn finish(self, path: &Path) -> anyhow::Result<()> {
        let mut events: Vec<Value> = Vec::new();
        self.finish_with(|e| events.push(e))?;
        std::fs::write(path, serde_json::to_vec(&events)?)?;
        Ok(())
    }

    /// Ends the trace and hands each event to `keep` as it arrives.
    pub(crate) fn finish_with(mut self, mut keep: impl FnMut(Value)) -> anyhow::Result<()> {
        self.socket
            .send(&json!({ "id": 2, "method": "Tracing.end" }).to_string())?;
        let deadline = Instant::now() + END_WAIT;
        while Instant::now() < deadline {
            let mut message: Value = serde_json::from_str(&self.socket.receive()?)?;
            match message["method"].as_str() {
                Some("Tracing.dataCollected") => {
                    if let Value::Array(batch) = message["params"]["value"].take() {
                        batch.into_iter().for_each(&mut keep);
                    }
                }
                Some("Tracing.tracingComplete") => return Ok(()),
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
