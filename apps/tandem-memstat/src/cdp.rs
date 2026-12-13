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

/// The browser's own DevTools socket, for commands to the whole browser.
pub fn browser(port: u16) -> anyhow::Result<Socket> {
    let version: Value = serde_json::from_str(&get(port, "/json/version")?)?;
    let url = version["webSocketDebuggerUrl"]
        .as_str()
        .context("no browser socket")?;
    let path = url
        .split_once(&format!(":{port}"))
        .map(|(_, p)| p.to_owned())
        .context("odd browser socket")?;
    Socket::connect(port, &path)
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
    /// The page's flat session on the browser socket, when attached through
    /// its tab. See [`Page::attach_tab`].
    session: Option<String>,
    /// The tab's session, which auto-attaches each new page in the tab, such
    /// as a prerendered one.
    tab_session: Option<String>,
    /// Pages the tab attached besides the current one, by target ID.
    others: Vec<(String, String)>,
    /// Commands every page in the tab gets, as it attaches.
    setup: Vec<(String, Value)>,
    /// Set when the followed page detached and no shown page took its place.
    /// The next call attaches the tab's shown page afresh.
    lost: bool,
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
            session: None,
            tab_session: None,
            others: Vec::new(),
            setup: Vec::new(),
            lost: false,
        })
    }

    /// Connects to `target` the way Puppeteer does: through the browser socket,
    /// to its tab target, then to the page the tab auto-attaches. Chromium
    /// refuses prerendering in a page with a DevTools session that has no tab
    /// target (`PrerenderingDisabledByDevTools`), as [`Page::attach`] makes.
    /// Falls back to [`Page::attach`] when the browser lists no tab for it.
    pub fn attach_tab(port: u16, target: &Target) -> anyhow::Result<Page> {
        match Self::through_tab(port, target) {
            Ok(page) => Ok(page),
            Err(error) => {
                tracing::warn!(%error, "no tab target, attaching to the page");
                Self::attach(port, target)
            }
        }
    }

    fn through_tab(port: u16, target: &Target) -> anyhow::Result<Page> {
        let version: Value =
            serde_json::from_str(&get(port, "/json/version")?).context("reading the version")?;
        let socket = version["webSocketDebuggerUrl"]
            .as_str()
            .context("no browser socket")?;
        let path = socket
            .split_once(&format!(":{port}"))
            .map(|(_, p)| p.to_owned())
            .context("odd browser socket")?;
        let mut page = Page {
            socket: Socket::connect(port, &path)?,
            next: 1,
            events: Vec::new(),
            keep: true,
            session: None,
            tab_session: None,
            others: Vec::new(),
            setup: Vec::new(),
            lost: false,
        };
        page.call("Target.setDiscoverTargets", json!({ "discover": true }))?;
        let tabs = page.call(
            "Target.getTargets",
            json!({ "filter": [{ "type": "tab" }] }),
        )?;
        let tab = tabs["targetInfos"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|t| t["type"] == "tab" && t["url"] == target.url.as_str())
            .and_then(|t| t["targetId"].as_str())
            .context("no tab target for the page")?
            .to_owned();
        let attached = page.call(
            "Target.attachToTarget",
            json!({ "targetId": tab, "flatten": true }),
        )?;
        let tab_session = attached["sessionId"]
            .as_str()
            .context("no tab session")?
            .to_owned();
        page.session = Some(tab_session.clone());
        page.call(
            "Target.setAutoAttach",
            json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true }),
        )?;
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut page_session = None;
        while page_session.is_none() && Instant::now() < deadline {
            page_session = page.take_events().into_iter().find_map(|e| {
                (e["method"] == "Target.attachedToTarget"
                    && e["sessionId"] == tab_session.as_str()
                    && e["params"]["targetInfo"]["type"] == "page")
                    .then(|| e["params"]["sessionId"].as_str().map(str::to_owned))?
            });
            if page_session.is_none() {
                let _ = page.call("Target.getTargets", json!({}));
            }
        }
        page.session = Some(page_session.context("the tab attached no page")?);
        let _ = page.call("Runtime.runIfWaitingForDebugger", json!({}));
        page.tab_session = Some(tab_session);
        page.others.clear();
        page.keep = false;
        page.events.clear();
        Ok(page)
    }

    /// Sends `method` to this page and to every page the tab attaches later,
    /// such as one prerendered and then shown in its place.
    pub fn call_on_every_page(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        self.setup.push((method.to_owned(), params.clone()));
        self.call(method, params)
    }

    /// Sends without waiting for the reply, which [`Page::call`] then skips.
    fn send_to(&mut self, session: &str, method: &str, params: Value) -> anyhow::Result<()> {
        let id = self.next;
        self.next += 1;
        let message = json!({ "id": id, "method": method, "params": params, "sessionId": session });
        self.socket.send(&message.to_string())
    }

    /// Follows the tab's pages: a new one gets the setup commands and runs, and
    /// a prerendered page that became the tab's own takes over the session.
    fn follow(&mut self, message: &Value) -> anyhow::Result<()> {
        let Some(tab) = self.tab_session.clone() else {
            return Ok(());
        };
        let params = &message["params"];
        match message["method"].as_str() {
            Some("Target.attachedToTarget")
                if message["sessionId"] == tab.as_str()
                    && params["targetInfo"]["type"] == "page" =>
            {
                let (Some(session), Some(target)) = (
                    params["sessionId"].as_str(),
                    params["targetInfo"]["targetId"].as_str(),
                ) else {
                    return Ok(());
                };
                let session = session.to_owned();
                for (method, params) in self.setup.clone() {
                    self.send_to(&session, &method, params)?;
                }
                self.send_to(&session, "Runtime.runIfWaitingForDebugger", json!({}))?;
                tracing::debug!(%target, %session, subtype = %params["targetInfo"]["subtype"], "tab attached a page");
                self.others.push((target.to_owned(), session));
            }
            Some("Target.targetInfoChanged") => {
                let info = &params["targetInfo"];
                let shown = info["subtype"].as_str().unwrap_or_default().is_empty();
                if let Some(at) = self
                    .others
                    .iter()
                    .position(|(t, _)| shown && info["targetId"] == t.as_str())
                {
                    let (_, session) = self.others.remove(at);
                    tracing::debug!(%session, "page shown, following it");
                    self.session = Some(session);
                    self.lost = false;
                }
            }
            Some("Target.detachedFromTarget") => {
                let gone = params["sessionId"].as_str();
                tracing::debug!(gone = ?gone, current = ?self.session, others = self.others.len(), "page detached");
                self.others.retain(|(_, s)| Some(s.as_str()) != gone);
                // The pages left in `others` are prerenders not yet shown, so
                // none of them is the tab's page. Find the shown one afresh.
                if gone.is_some() && gone == self.session.as_deref() {
                    self.lost = true;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Keeps the events that arrive from now on, for [`Page::take_events`].
    pub fn keep_events(&mut self) {
        self.keep = true;
    }

    /// The events kept since the last call, in order.
    pub fn take_events(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.events)
    }

    /// Attaches the tab's shown page afresh, after the followed one detached.
    /// Goes through the tab target again, as [`Page::attach_tab`] does, since
    /// Chromium refuses to prerender in a page attached on its own. Each page
    /// the tab attaches gets the setup commands. Takes the first tab, so a run
    /// with several tabs can follow the wrong one.
    fn reattach(&mut self) -> anyhow::Result<()> {
        self.lost = false;
        self.session = None;
        let tabs = self.call(
            "Target.getTargets",
            json!({ "filter": [{ "type": "tab" }] }),
        )?;
        let tab = tabs["targetInfos"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|t| t["targetId"].as_str())
            .context("no tab to attach")?
            .to_owned();
        if let Some(old) = self.tab_session.take() {
            let _ = self.call("Target.detachFromTarget", json!({ "sessionId": old }));
        }
        self.others.clear();
        let attached = self.call(
            "Target.attachToTarget",
            json!({ "targetId": tab, "flatten": true }),
        )?;
        let tab_session = attached["sessionId"]
            .as_str()
            .context("no tab session")?
            .to_owned();
        self.tab_session = Some(tab_session.clone());
        self.session = Some(tab_session);
        self.call(
            "Target.setAutoAttach",
            json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true }),
        )?;
        self.session = None;
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let targets = self.call("Target.getTargets", json!({}))?;
            let shown = |id: &str| {
                targets["targetInfos"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|t| {
                        t["targetId"] == id
                            && t["type"] == "page"
                            && t["subtype"].as_str().unwrap_or_default().is_empty()
                    })
            };
            if let Some(at) = self.others.iter().position(|(id, _)| shown(id)) {
                let (target, session) = self.others.remove(at);
                tracing::debug!(%target, %session, "page lost, followed the tab's shown page");
                self.session = Some(session);
                // A script for new documents also runs in this one, which
                // loaded before the attach.
                for (method, params) in self.setup.clone() {
                    if method == "Page.addScriptToEvaluateOnNewDocument" {
                        let source = params["source"].clone();
                        self.call("Runtime.evaluate", json!({ "expression": source }))?;
                    }
                }
                return Ok(());
            }
        }
        bail!("the tab attached no shown page")
    }

    /// Sends `method` and waits for its reply, skipping events. A page session
    /// the browser no longer knows, with no detach seen, is lost too: the tab's
    /// shown page is attached afresh and the call sent again, once. Input is
    /// never sent twice: input to a page that gave way did its work there.
    pub fn call(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        let before = self.session.clone();
        match self.call_once(method, params.clone()) {
            Err(error)
                if self.tab_session.is_some()
                    && before != self.tab_session
                    && error
                        .to_string()
                        .contains("Session with given id not found") =>
            {
                tracing::debug!(method, "page session gone");
                if self.session == before {
                    self.lost = true;
                }
                if method.starts_with("Input.") {
                    return Ok(Value::Null);
                }
                self.call_once(method, params)
            }
            result => result,
        }
    }

    fn call_once(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        if self.lost {
            self.reattach()?;
        }
        let id = self.next;
        self.next += 1;
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = &self.session {
            message["sessionId"] = json!(session);
        }
        self.socket.send(&message.to_string())?;
        let sent_to = self.session.clone();
        let mut deadline = Instant::now() + Duration::from_secs(30);
        let mut lost_at = None;
        while Instant::now() < deadline {
            let reply: Value = serde_json::from_str(&self.socket.receive()?)?;
            self.follow(&reply)?;
            // The page this went to gave way to a prerendered one, and may never
            // reply. `call` sends it again to the new page.
            let page = sent_to.is_some() && sent_to != self.tab_session;
            if page && self.session != sent_to {
                bail!("{method}: Session with given id not found (the followed page changed)");
            }
            // It detached: wait a moment for the page that takes its place.
            if page && self.lost && lost_at.is_none() {
                let at = Instant::now() + Duration::from_secs(1);
                lost_at = Some(at);
                deadline = deadline.min(at);
            }
            if reply["id"].as_u64() != Some(id) {
                let ours = self.session.is_none()
                    || reply["method"] == "Target.attachedToTarget"
                    || reply["sessionId"].as_str() == self.session.as_deref();
                if self.keep && ours && reply.get("method").is_some() {
                    self.events.push(reply);
                }
                continue;
            }
            if let Some(error) = reply.get("error") {
                bail!("{method}: {error}");
            }
            return Ok(reply["result"].clone());
        }
        if lost_at.is_some() {
            bail!("{method}: Session with given id not found (the followed page detached)");
        }
        bail!("{method}: no reply")
    }

    /// The tab's page targets as the browser lists them, and the sessions this
    /// side follows, for a log line when a page goes missing.
    pub fn describe(&mut self) -> String {
        let session = self.session.take();
        let targets = self.call("Target.getTargets", json!({}));
        self.session = session;
        let pages: Vec<String> = targets
            .map(|t| {
                t["targetInfos"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|t| t["type"] == "page")
                    .map(|t| {
                        format!(
                            "{} {} {} attached={}",
                            t["targetId"].as_str().unwrap_or_default(),
                            t["subtype"].as_str().unwrap_or("-"),
                            t["url"].as_str().unwrap_or_default(),
                            t["attached"]
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        format!(
            "session {:?}, others {:?}, pages [{}]",
            self.session,
            self.others,
            pages.join("; ")
        )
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
