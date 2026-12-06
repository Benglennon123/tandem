//! The little of the DevTools protocol the benchmarks need: the browser's version,
//! list and open tabs over HTTP, and send commands to one page over its WebSocket.

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::ws::Socket;

/// A tab, as `/json/list` gives it.
#[derive(Debug, Clone, Deserialize)]
pub struct Target {
    /// Its DevTools ID.
    pub id: String,
    /// `page` for a tab.
    #[serde(rename = "type")]
    pub kind: String,
    /// Its URL now. A new tab lists `about:blank` until its page commits.
    pub url: String,
    /// Where to reach it.
    #[serde(rename = "webSocketDebuggerUrl", default)]
    pub socket: String,
}

/// Every tab the browser lists.
pub fn pages(port: u16) -> anyhow::Result<Vec<Target>> {
    let all: Vec<Target> =
        serde_json::from_str(&request(port, "GET", "/json/list")?).context("reading targets")?;
    Ok(all.into_iter().filter(|t| t.kind == "page").collect())
}

/// One request to the DevTools server's HTTP side, such as `/json/version`.
pub fn get(port: u16, path: &str) -> anyhow::Result<String> {
    request(port, "GET", path)
}

/// The browser's product and version, such as `Chrome/158.0.8127.108`, as
/// `/json/version` gives it.
pub fn version(port: u16) -> anyhow::Result<String> {
    let body: Value = serde_json::from_str(&request(port, "GET", "/json/version")?)
        .context("reading the version")?;
    Ok(body["Browser"].as_str().unwrap_or_default().to_owned())
}

/// Opens `url` in a new tab in front, as a person opening a tab does.
pub fn open(port: u16, url: &str) -> anyhow::Result<()> {
    let target: Target = serde_json::from_str(&request(port, "PUT", &format!("/json/new?{url}"))?)
        .context("reading the new tab")?;
    request(port, "GET", &format!("/json/activate/{}", target.id))?;
    Ok(())
}

/// Opens `url` in a new tab in front and returns it, without waiting for it.
pub fn new_tab(port: u16, url: &str) -> anyhow::Result<Target> {
    let target: Target = serde_json::from_str(&request(port, "PUT", &format!("/json/new?{url}"))?)
        .context("reading the new tab")?;
    request(port, "GET", &format!("/json/activate/{}", target.id))?;
    Ok(target)
}

/// Brings the tab `id` to the front, as clicking it does.
pub fn activate(port: u16, id: &str) -> anyhow::Result<()> {
    request(port, "GET", &format!("/json/activate/{id}"))?;
    Ok(())
}

/// Closes the tab `id`.
pub fn close(port: u16, id: &str) -> anyhow::Result<()> {
    request(port, "GET", &format!("/json/close/{id}"))?;
    Ok(())
}

/// One request to the DevTools server, returning the body.
fn request(port: u16, method: &str, path: &str) -> anyhow::Result<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).context("connecting to devtools")?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )?;
    // Chromium may keep the connection open, so read the head, then as many bytes
    // as it says the body has.
    let mut response = Vec::new();
    let mut chunk = [0u8; 8192];
    let body_at = loop {
        if let Some(at) = response.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        let n = stream.read(&mut chunk).context("reading devtools")?;
        if n == 0 {
            bail!("devtools closed before the head");
        }
        response.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&response[..body_at]).into_owned();
    if !head.starts_with("HTTP/1.1 200") {
        bail!("{path}: {}", head.lines().next().unwrap_or_default());
    }
    let length = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())?
        })
        .context("no content length")?;
    while response.len() < body_at + length {
        let n = stream.read(&mut chunk).context("reading devtools")?;
        if n == 0 {
            bail!("devtools closed mid body");
        }
        response.extend_from_slice(&chunk[..n]);
    }
    Ok(String::from_utf8_lossy(&response[body_at..body_at + length]).into_owned())
}

/// A DevTools session on one page.
pub struct Page {
    socket: Socket,
    next: u64,
    /// Events that arrived while waiting for replies, kept once
    /// [`Page::keep_events`] is on.
    events: Vec<Value>,
    keep: bool,
}

impl Page {
    /// Connects to `target`.
    pub fn attach(port: u16, target: &Target) -> anyhow::Result<Page> {
        let path = target
            .socket
            .split_once(&format!("127.0.0.1:{port}"))
            .map(|(_, path)| path.to_owned())
            .or_else(|| {
                target
                    .socket
                    .split_once(&format!("localhost:{port}"))
                    .map(|(_, p)| p.to_owned())
            })
            .context("the page has no DevTools socket")?;
        Ok(Page {
            socket: Socket::connect(port, &path)?,
            next: 1,
            events: Vec::new(),
            keep: false,
        })
    }

    /// Keeps the events that arrive from now on, for [`Page::take_events`].
    pub fn keep_events(&mut self) {
        self.keep = true;
    }

    /// The events kept since the last call, in order.
    pub fn take_events(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.events)
    }

    /// Sends `method` and waits for its reply, skipping events.
    pub fn call(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        let id = self.next;
        self.next += 1;
        self.socket
            .send(&json!({ "id": id, "method": method, "params": params }).to_string())?;
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            let reply: Value = serde_json::from_str(&self.socket.receive()?)?;
            if reply["id"].as_u64() != Some(id) {
                if self.keep && reply.get("method").is_some() {
                    self.events.push(reply);
                }
                continue;
            }
            if let Some(error) = reply.get("error") {
                bail!("{method}: {error}");
            }
            return Ok(reply["result"].clone());
        }
        bail!("{method}: no reply")
    }

    /// Runs `expression` in the page and returns its value.
    pub fn evaluate(&mut self, expression: &str) -> anyhow::Result<Value> {
        let result = self.call(
            "Runtime.evaluate",
            json!({ "expression": expression, "returnByValue": true, "awaitPromise": true }),
        )?;
        if let Some(exception) = result.get("exceptionDetails") {
            bail!("the page threw: {exception}");
        }
        Ok(result["result"]["value"].clone())
    }
}
