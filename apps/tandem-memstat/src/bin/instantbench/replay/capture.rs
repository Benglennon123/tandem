//! Captures every response a browser fetches from the network, with how long
//! each took, for the recording. It watches the whole browser on its own
//! DevTools socket, in a thread, attaching to every page, frame and worker as
//! it starts, service workers too, so a site's iframes and workers are kept
//! as well as its page. The HTTP cache is off on each, and pages bypass their
//! service worker, so every request goes out.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context as _, bail};
use base64::Engine as _;
use serde_json::{Value, json};
use tandem_memstat::cdp;
use tandem_memstat::ws::Socket;

use super::archive::{Entry, Timing, body_key, keep_header};

/// Bodies larger than this are kept empty: long video and the like, which no
/// page needs to open. App bundles reach 10 MB and more, so it sits well above.
const MAX_BODY: usize = 64 << 20;
/// Pieces of a body that arrive closer together than this are kept as one.
const PIECE_GAP_MS: f64 = 8.0;
/// Targets whose network is kept.
const WATCHED: [&str; 6] = [
    "tab",
    "page",
    "iframe",
    "worker",
    "service_worker",
    "shared_worker",
];

/// A capture running in its thread.
pub(crate) struct Capture {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<anyhow::Result<Vec<Entry>>>,
}

impl Capture {
    /// Starts capturing the browser on `port`, writing bodies into `bodies`,
    /// each named `prefix` and a count.
    pub(crate) fn start(port: u16, bodies: &Path, prefix: String) -> anyhow::Result<Capture> {
        let socket = cdp::browser(port)?;
        let stop = Arc::new(AtomicBool::new(false));
        let mut watch = Watch {
            socket,
            next: 1,
            pending: VecDeque::new(),
            requests: HashMap::new(),
            streams: HashMap::new(),
            entries: Vec::new(),
            bodies: bodies.to_owned(),
            prefix,
            count: 0,
        };
        watch.send(None, "Target.setAutoAttach", auto_attach())?;
        let flag = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                watch.step()?;
            }
            Ok(watch.entries)
        });
        Ok(Capture { stop, thread })
    }

    /// Stops, and returns what it kept.
    pub(crate) fn finish(self) -> anyhow::Result<Vec<Entry>> {
        self.stop.store(true, Ordering::Relaxed);
        match self.thread.join() {
            Ok(result) => result,
            Err(_) => bail!("the capture thread panicked"),
        }
    }
}

fn auto_attach() -> Value {
    json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true })
}

/// One request on its way, by session and request ID.
#[derive(Debug, Default)]
struct Pending {
    method: String,
    post: Option<Vec<u8>>,
    response: Option<Value>,
    /// For a document, its body as it streams in. Chromium may keep no body
    /// for a document whose frame moved on, as after a redirect in the page.
    streamed: Option<Vec<u8>>,
    /// Each piece of the body: when, on Chromium's clock in seconds, and its
    /// decoded bytes.
    pieces: Vec<(f64, u64)>,
}

/// The capture's state, owned by its thread.
struct Watch {
    socket: Socket,
    next: u64,
    /// Messages read while waiting for a reply, to handle next.
    pending: VecDeque<Value>,
    requests: HashMap<(String, String), Pending>,
    /// Commands that started streaming a document's body, by command ID.
    streams: HashMap<u64, (String, String)>,
    entries: Vec<Entry>,
    bodies: PathBuf,
    prefix: String,
    count: usize,
}

impl Watch {
    /// Sends a command without waiting for its reply.
    fn send(&mut self, session: Option<&str>, method: &str, params: Value) -> anyhow::Result<u64> {
        let id = self.next;
        self.next += 1;
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(s) = session {
            message["sessionId"] = json!(s);
        }
        self.socket.send(&message.to_string())?;
        Ok(id)
    }

    /// Sends a command and waits for its reply, keeping what else arrives.
    fn call(&mut self, session: &str, method: &str, params: Value) -> anyhow::Result<Value> {
        let id = self.send(Some(session), method, params)?;
        loop {
            let message: Value = serde_json::from_str(&self.socket.receive()?)?;
            if message["id"].as_u64() == Some(id) {
                if let Some(error) = message.get("error") {
                    bail!("{method}: {error}");
                }
                return Ok(message["result"].clone());
            }
            self.pending.push_back(message);
        }
    }

    /// Handles one message, waiting a little for one.
    fn step(&mut self) -> anyhow::Result<()> {
        let message = match self.pending.pop_front() {
            Some(m) => m,
            None => match self.socket.receive_within(Duration::from_millis(100))? {
                Some(text) => serde_json::from_str(&text)?,
                None => return Ok(()),
            },
        };
        let Some(method) = message["method"].as_str() else {
            // A document's body so far, once it streams.
            let at = message["id"]
                .as_u64()
                .and_then(|id| self.streams.remove(&id));
            if let Some(p) = at.and_then(|at| self.requests.get_mut(&at))
                && let Some(streamed) = p.streamed.as_mut()
            {
                let so_far = message["result"]["bufferedData"]
                    .as_str()
                    .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok());
                match so_far {
                    Some(mut so_far) => {
                        so_far.append(streamed);
                        *streamed = so_far;
                    }
                    None => p.streamed = None,
                }
            }
            return Ok(());
        };
        let session = message["sessionId"].as_str().unwrap_or_default().to_owned();
        let params = &message["params"];
        let id = params["requestId"].as_str().unwrap_or_default().to_owned();
        let at = (session.clone(), id);
        match method {
            "Target.attachedToTarget" => self.attached(params)?,
            "Network.requestWillBeSent" => {
                if params["redirectResponse"].is_object()
                    && let Some(old) = self.requests.remove(&at)
                {
                    self.keep(&old.method, None, &params["redirectResponse"], &[], None);
                }
                let request = &params["request"];
                let post = request["postDataEntries"]
                    .as_array()
                    .map(|entries| {
                        entries
                            .iter()
                            .filter_map(|e| e["bytes"].as_str())
                            .filter_map(|b| {
                                base64::engine::general_purpose::STANDARD.decode(b).ok()
                            })
                            .flatten()
                            .collect::<Vec<u8>>()
                    })
                    .or_else(|| request["postData"].as_str().map(|p| p.as_bytes().to_vec()));
                self.requests.insert(
                    at,
                    Pending {
                        method: request["method"].as_str().unwrap_or("GET").to_owned(),
                        post,
                        ..Pending::default()
                    },
                );
            }
            "Network.responseReceived" => {
                let document = params["type"] == "Document";
                if let Some(p) = self.requests.get_mut(&at) {
                    p.response = Some(params["response"].clone());
                    if document {
                        p.streamed = Some(Vec::new());
                    }
                }
                if document && self.requests.contains_key(&at) {
                    let id = self.send(
                        Some(&session),
                        "Network.streamResourceContent",
                        json!({ "requestId": at.1 }),
                    )?;
                    self.streams.insert(id, at);
                }
            }
            "Network.dataReceived" => {
                if let Some(p) = self.requests.get_mut(&at) {
                    let when = params["timestamp"].as_f64().unwrap_or_default();
                    let bytes = params["dataLength"].as_u64().unwrap_or_default();
                    p.pieces.push((when, bytes));
                    if let (Some(streamed), Some(data)) =
                        (p.streamed.as_mut(), params["data"].as_str())
                        && let Ok(mut data) = base64::engine::general_purpose::STANDARD.decode(data)
                    {
                        streamed.append(&mut data);
                    }
                }
            }
            "Network.loadingFinished" => {
                let Some(done) = self.requests.remove(&at) else {
                    return Ok(());
                };
                let Some(response) = done.response else {
                    return Ok(());
                };
                if skipped(&done.method, &response) {
                    return Ok(());
                }
                let url = response["url"].as_str().unwrap_or_default().to_owned();
                let body = match done.streamed.filter(|b| !b.is_empty()) {
                    Some(streamed) => Some(streamed),
                    None => self
                        .call(
                            &session,
                            "Network.getResponseBody",
                            json!({ "requestId": at.1 }),
                        )
                        .inspect_err(|error| tracing::debug!(url, %error, "no body"))
                        .ok()
                        .and_then(|reply| {
                            let text = reply["body"].as_str()?;
                            if reply["base64Encoded"].as_bool() == Some(true) {
                                base64::engine::general_purpose::STANDARD.decode(text).ok()
                            } else {
                                Some(text.as_bytes().to_vec())
                            }
                        }),
                };
                // A response whose body is gone, such as a prefetch's, would
                // replay empty and replace the page's own. It is not kept.
                let Some(body) = body else {
                    return Ok(());
                };
                let finished = params["timestamp"].as_f64();
                let before = self.entries.len();
                self.keep(
                    &done.method,
                    done.post.as_deref(),
                    &response,
                    &done.pieces,
                    finished,
                );
                if self.entries.len() > before
                    && let Some(entry) = self.entries.last_mut()
                    && body.len() <= MAX_BODY
                {
                    let name = format!("{}{}", self.prefix, self.count);
                    self.count += 1;
                    if std::fs::write(self.bodies.join(&name), body).is_ok() {
                        entry.body = Some(name);
                    }
                }
            }
            "Network.loadingFailed" => {
                self.requests.remove(&at);
            }
            _ => {}
        }
        Ok(())
    }

    /// Watches a target that just attached, then lets it run.
    fn attached(&mut self, params: &Value) -> anyhow::Result<()> {
        let session = params["sessionId"]
            .as_str()
            .context("no session")?
            .to_owned();
        let kind = params["targetInfo"]["type"].as_str().unwrap_or_default();
        let s = Some(session.as_str());
        if WATCHED.contains(&kind) {
            if kind != "tab" {
                self.send(
                    s,
                    "Network.enable",
                    json!({ "maxTotalBufferSize": 1_000_000_000, "maxResourceBufferSize": 70_000_000,
                        "enableDurableMessages": true }),
                )?;
                self.send(
                    s,
                    "Network.setCacheDisabled",
                    json!({ "cacheDisabled": true }),
                )?;
                // A page's requests go to the network, not its service worker,
                // so each is kept with its body. A worker's navigation preload
                // has none to read. The worker still installs, and what it
                // fetches is kept from its own target.
                if kind == "page" || kind == "iframe" {
                    self.send(
                        s,
                        "Network.setBypassServiceWorker",
                        json!({ "bypass": true }),
                    )?;
                }
            }
            self.send(s, "Target.setAutoAttach", auto_attach())?;
        }
        self.send(s, "Runtime.runIfWaitingForDebugger", json!({}))?;
        Ok(())
    }

    /// Adds a response as an entry, its body still to come.
    fn keep(
        &mut self,
        method: &str,
        post: Option<&[u8]>,
        response: &Value,
        pieces: &[(f64, u64)],
        finished: Option<f64>,
    ) {
        let url = response["url"].as_str().unwrap_or_default();
        if !url.starts_with("http") {
            return;
        }
        let headers = response["headers"]
            .as_object()
            .map(|all| {
                all.iter()
                    .filter(|(name, _)| keep_header(name))
                    .map(|(name, value)| {
                        (
                            name.to_ascii_lowercase(),
                            value.as_str().unwrap_or_default().to_owned(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.entries.push(Entry {
            url: url.to_owned(),
            method: method.to_owned(),
            body_key: (method == "POST").then(|| post.map(body_key)).flatten(),
            status: response["status"]
                .as_u64()
                .and_then(|s| u16::try_from(s).ok())
                .unwrap_or(200),
            headers,
            body: None,
            timing: timing(&response["timing"], pieces, finished),
            first: None,
        });
    }
}

/// Whether a finished response is not one to replay: not from the network,
/// or a preflight, which the replay answers itself.
fn skipped(method: &str, response: &Value) -> bool {
    method == "OPTIONS"
        || response["fromDiskCache"].as_bool() == Some(true)
        || response["fromServiceWorker"].as_bool() == Some(true)
        || response["fromPrefetchCache"].as_bool() == Some(true)
        || response["status"].as_u64().unwrap_or_default() == 0
}

/// A response's timing from Chromium's `ResourceTiming`, the pieces of its
/// body, and when it finished, all on Chromium's clock in seconds.
fn timing(t: &Value, pieces: &[(f64, u64)], finished: Option<f64>) -> Option<Timing> {
    let start = t["requestTime"].as_f64()?;
    let sent = t["sendEnd"].as_f64()?;
    let first = t["receiveHeadersStart"]
        .as_f64()
        .filter(|v| *v > 0.0)
        .or_else(|| t["receiveHeadersEnd"].as_f64())?;
    let connect = match (t["connectStart"].as_f64(), t["connectEnd"].as_f64()) {
        (Some(a), Some(b)) if a >= 0.0 && b > a => Some(b - a),
        _ => None,
    };
    let headers_at = start + first / 1000.0;
    Some(Timing {
        ttfb_ms: (first - sent).max(0.0),
        connect_ms: connect,
        chunks: body_pieces(headers_at, pieces, finished),
    })
}

/// The body's pieces as bytes so far and ms after the first byte, with pieces
/// closer than [`PIECE_GAP_MS`] joined, ending when it finished.
fn body_pieces(headers_at: f64, pieces: &[(f64, u64)], finished: Option<f64>) -> Vec<(u64, f64)> {
    let mut out: Vec<(u64, f64)> = Vec::new();
    let mut total = 0;
    for &(when, bytes) in pieces {
        total += bytes;
        let ms = ((when - headers_at) * 1000.0).max(0.0);
        match out.last_mut() {
            Some(last) if ms - last.1 < PIECE_GAP_MS => *last = (total, ms.max(last.1)),
            _ => out.push((total, ms)),
        }
    }
    if let (Some(done), Some(last)) = (finished, out.last_mut()) {
        last.1 = last.1.max(((done - headers_at) * 1000.0).max(0.0));
    }
    // A body that came at once needs no pieces.
    if out.len() == 1 && out[0].1 < PIECE_GAP_MS {
        out.clear();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_pieces_join_and_the_last_ends_at_the_finish() {
        let pieces = [(10.000, 100), (10.003, 100), (10.200, 50), (10.204, 50)];
        let got = body_pieces(10.0, &pieces, Some(10.250));
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].0, 200);
        assert_eq!(got[1].0, 300);
        assert!((got[1].1 - 250.0).abs() < 1e-6);
        assert!(body_pieces(10.0, &[(10.001, 9)], Some(10.002)).is_empty());
    }

    #[test]
    fn timing_reads_the_servers_time_and_a_new_connection() -> anyhow::Result<()> {
        let t = json!({ "requestTime": 100.0, "connectStart": 2.0, "connectEnd": 40.0,
            "sendEnd": 41.0, "receiveHeadersStart": 241.0, "receiveHeadersEnd": 242.0 });
        let timing = timing(&t, &[], Some(100.3)).context("no timing")?;
        assert!((timing.ttfb_ms - 200.0).abs() < 1e-9);
        assert_eq!(timing.connect_ms, Some(38.0));
        let reused = json!({ "requestTime": 1.0, "connectStart": -1.0, "connectEnd": -1.0,
            "sendEnd": 1.0, "receiveHeadersEnd": 31.0 });
        let timing = super::timing(&reused, &[], None).context("no timing")?;
        assert_eq!((timing.ttfb_ms, timing.connect_ms), (30.0, None));
        Ok(())
    }

    #[test]
    fn cached_and_preflight_responses_are_skipped() {
        assert!(skipped("OPTIONS", &json!({ "status": 204 })));
        assert!(skipped(
            "GET",
            &json!({ "status": 200, "fromServiceWorker": true })
        ));
        assert!(!skipped("POST", &json!({ "status": 200 })));
    }
}
