//! Connects a docked DevTools frontend to its page, over a WebSocket on 127.0.0.1.
//!
//! Each open DevTools gets a random path. Only Chromium's DevTools page may connect,
//! once per path at a time, and its messages reach that one page and no other. No
//! Chromium debugging port is opened, so nothing else on the Mac can reach a tab.
//!
//! Sockets run on threads of their own. Messages to and from the page go through
//! its in-process DevTools channel on the UI thread. The wire format and the ID
//! ranges are in [`crate::devtools_wire`]. See ADR 0077.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError, mpsc};
use std::time::Duration;

use cef::*;
use serde_json::{Value, json};

use crate::devtools_embedder as embedder;
use crate::devtools_wire::{self as wire, FRONTEND_IDS, FRONTEND_ORIGIN, Frame};
use crate::embed::{devtools, post_to_ui};
use crate::{browsers, targets};

/// The ID of tandem's own call that finds the element to inspect. Below the
/// frontend's range, so its reply never reaches the frontend as a reply.
const INSPECT_ID: i64 = FRONTEND_IDS - 1;

/// The path, after a DevTools' own, of its host's embedder connection.
const EMBEDDER_PATH: &str = "/embedder";

/// How long a new connection may take to send its request.
const HEAD_TIMEOUT: Duration = Duration::from_secs(5);

/// Calls that undo what the frontend left on the page when it goes, besides the
/// domains it enabled: emulation and a disabled cache.
const CLEANUP: [(&str, &str); 4] = [
    ("Emulation.clearDeviceMetricsOverride", "{}"),
    (
        "Emulation.setEmulatedMedia",
        r#"{"media":"","features":[]}"#,
    ),
    ("Network.setCacheDisabled", r#"{"cacheDisabled":false}"#),
    ("Emulation.setTouchEmulationEnabled", r#"{"enabled":false}"#),
];

/// What the socket's writer sends.
enum Out {
    /// A message from the page's channel.
    Page(Vec<u8>),
    /// A pong.
    Pong(Vec<u8>),
}

/// One open DevTools' place on the wire.
struct Slot {
    inspected: i32,
    /// The protocol connection now, to end it when DevTools close.
    stream: Option<TcpStream>,
    /// The embedder connection now, from tandem's DevTools host.
    embedder: Option<TcpStream>,
    /// Shared with the connection's threads.
    state: Arc<Mutex<Pending>>,
}

/// Domains an agent's session needs on, which the frontend leaves on while one listens.
const AGENT_DOMAINS: [&str; 4] = ["DOM", "Accessibility", "Page", "Network"];

/// What waits on the frontend being ready, and what it changed on the page.
#[derive(Default)]
struct Pending {
    /// Domains the frontend enabled, to disable when it goes. The page's channel is
    /// shared, so a domain left on would not report its state to the next frontend.
    enabled: Vec<String>,
    /// A point to inspect once the frontend has the document.
    inspect: Option<(i32, i32)>,
    /// The frontend's own ID for its first `DOM.getDocument` call.
    get_document: Option<i64>,
    /// Whether the frontend has the document, so an inspect can go at once.
    has_document: bool,
}

/// Open DevTools by path.
static SLOTS: LazyLock<Mutex<HashMap<String, Slot>>> = LazyLock::new(Mutex::default);

/// The port tandem listens on, once it has started.
static PORT: OnceLock<Option<u16>> = OnceLock::new();

fn slots() -> MutexGuard<'static, HashMap<String, Slot>> {
    SLOTS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lock(state: &Mutex<Pending>) -> MutexGuard<'_, Pending> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

thread_local! {
    /// The observer on each inspected page's channel, while its frontend is connected.
    static OBSERVERS: std::cell::RefCell<HashMap<i32, Registration>> =
        std::cell::RefCell::new(HashMap::new());
}

/// The frontend's address for a page, on a new random path. Starts listening the
/// first time. `console` opens it on the console. `None` if tandem cannot listen.
pub(crate) fn frontend_url(inspected: i32, console: bool) -> Option<String> {
    let port = (*PORT.get_or_init(listen))?;
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    let path: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    slots().insert(
        path.clone(),
        Slot {
            inspected,
            stream: None,
            embedder: None,
            state: Arc::default(),
        },
    );
    let panel = if console { "&panel=console" } else { "" };
    // `can_dock` lets the frontend dock itself, as Chrome's does.
    Some(format!(
        "devtools://devtools/bundled/devtools_app.html?ws=127.0.0.1:{port}/{path}&can_dock=true{panel}"
    ))
}

/// Inspects the element at a point in the page's view, in CSS pixels, now or once
/// the frontend has the document.
pub(crate) fn inspect(inspected: i32, x: i32, y: i32) {
    let state = slots()
        .values()
        .find(|s| s.inspected == inspected)
        .map(|s| Arc::clone(&s.state));
    let Some(state) = state else { return };
    let ready = {
        let mut pending = lock(&state);
        pending.inspect = Some((x, y));
        pending.has_document
    };
    if ready {
        ask_node(inspected, &state);
    }
}

/// The page's DevTools closed. Ends their connection and forgets their path.
pub(crate) fn close(inspected: i32) {
    let gone: Vec<Slot> = {
        let mut all = slots();
        let paths: Vec<String> = all
            .iter()
            .filter(|(_, s)| s.inspected == inspected)
            .map(|(p, _)| p.clone())
            .collect();
        paths.iter().filter_map(|p| all.remove(p)).collect()
    };
    // Ending the connection ends its thread, which undoes what the frontend left.
    for slot in gone {
        for stream in [slot.stream, slot.embedder].into_iter().flatten() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

/// Listens on a free port of 127.0.0.1, on a thread of its own.
fn listen() -> Option<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .inspect_err(|err| tracing::warn!(%err, "devtools bridge could not listen"))
        .ok()?;
    let port = listener.local_addr().ok()?.port();
    let started = std::thread::Builder::new()
        .name("devtools-bridge".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = std::thread::Builder::new()
                    .name("devtools-socket".into())
                    .spawn(move || serve(stream));
            }
        });
    if let Err(err) = started {
        tracing::warn!(%err, "devtools bridge could not start");
        return None;
    }
    tracing::info!(port, "devtools bridge listening");
    Some(port)
}

/// Reads the request head, up to the blank line.
fn read_head(stream: &mut TcpStream) -> Option<String> {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() >= wire::MAX_HEAD || stream.read(&mut byte).ok()? == 0 {
            return None;
        }
        head.push(byte[0]);
    }
    head.truncate(head.len() - 4);
    String::from_utf8(head).ok()
}

/// Runs one connection: checks it, then passes messages both ways until it ends.
fn serve(mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(HEAD_TIMEOUT));
    let Some(upgrade) = read_head(&mut stream).and_then(|h| wire::parse_upgrade(&h)) else {
        let _ = stream.write_all(wire::REFUSED.as_bytes());
        return;
    };
    let path = upgrade.path.trim_start_matches('/').to_owned();
    if let Some(token) = path.strip_suffix(EMBEDDER_PATH) {
        let origin_ok = upgrade.origin.as_deref() == Some(FRONTEND_ORIGIN);
        serve_embedder(stream, &upgrade.key, token, origin_ok);
        return;
    }
    let claimed = (upgrade.origin.as_deref() == Some(FRONTEND_ORIGIN))
        .then(|| {
            let mut all = slots();
            let slot = all.get_mut(&path).filter(|s| s.stream.is_none())?;
            slot.stream = stream.try_clone().ok();
            Some((slot.inspected, Arc::clone(&slot.state)))
        })
        .flatten();
    let Some((inspected, state)) = claimed else {
        tracing::warn!("devtools bridge refused a connection");
        let _ = stream.write_all(wire::REFUSED.as_bytes());
        return;
    };
    if stream
        .write_all(wire::accept_response(&upgrade.key).as_bytes())
        .is_err()
    {
        release(&path);
        return;
    }
    let _ = stream.set_read_timeout(None);
    let _ = stream.set_nodelay(true);
    tracing::info!(browser = inspected, "devtools frontend connected");
    {
        // A new connection, as after the frontend reloads: it asks for the document
        // again. A point to inspect still waits.
        let mut pending = lock(&state);
        pending.get_document = None;
        pending.has_document = false;
        pending.enabled.clear();
    }

    let (tx, rx) = mpsc::channel::<Out>();
    let observer_tx = tx.clone();
    post_to_ui(move || attach(inspected, observer_tx));
    if let Ok(out) = stream.try_clone() {
        let state = Arc::clone(&state);
        let _ = std::thread::Builder::new()
            .name("devtools-writer".into())
            .spawn(move || write_loop(out, &rx, inspected, &state));
    }
    read_loop(&mut stream, &tx, inspected, &state);
    drop(tx);
    let _ = stream.shutdown(Shutdown::Both);
    release(&path);
    let enabled = std::mem::take(&mut lock(&state).enabled);
    post_to_ui(move || detach(inspected, &enabled));
    tracing::info!(browser = inspected, "devtools frontend disconnected");
}

/// Runs the embedder connection from tandem's DevTools host: hands what the app
/// must do to the UI thread.
fn serve_embedder(mut stream: TcpStream, key: &str, token: &str, origin_ok: bool) {
    let claimed = origin_ok
        .then(|| {
            let mut all = slots();
            let slot = all.get_mut(token).filter(|s| s.embedder.is_none())?;
            slot.embedder = stream.try_clone().ok();
            Some(slot.inspected)
        })
        .flatten();
    let Some(inspected) = claimed else {
        tracing::warn!("devtools bridge refused an embedder connection");
        let _ = stream.write_all(wire::REFUSED.as_bytes());
        return;
    };
    if stream
        .write_all(wire::accept_response(key).as_bytes())
        .is_ok()
    {
        let _ = stream.set_read_timeout(None);
        let _ = stream.set_nodelay(true);
        embedder_loop(&mut stream, inspected);
    }
    let _ = stream.shutdown(Shutdown::Both);
    if let Some(slot) = slots().get_mut(token) {
        slot.embedder = None;
    }
}

fn embedder_loop(stream: &mut TcpStream, inspected: i32) {
    let mut decoder = wire::Decoder::default();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match stream.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        let Ok(frames) = decoder.push(&buf[..n]) else {
            return;
        };
        for frame in frames {
            match frame {
                Frame::Text(raw) => {
                    if let Some(action) = embedder::read(&raw) {
                        post_to_ui(move || {
                            crate::docked_devtools::embedder_action(inspected, action)
                        });
                    }
                }
                Frame::Ping(payload) => {
                    if stream.write_all(&wire::pong_frame(&payload)).is_err() {
                        return;
                    }
                }
                Frame::Close => return,
            }
        }
    }
}

/// Lets the frontend connect again on the same path, as after it reloads.
fn release(path: &str) {
    if let Some(slot) = slots().get_mut(path) {
        slot.stream = None;
    }
}

/// Passes the frontend's calls to the page.
fn read_loop(
    stream: &mut TcpStream,
    tx: &mpsc::Sender<Out>,
    inspected: i32,
    state: &Mutex<Pending>,
) {
    let mut decoder = wire::Decoder::default();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match stream.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        let Ok(frames) = decoder.push(&buf[..n]) else {
            return;
        };
        for frame in frames {
            match frame {
                Frame::Text(message) => {
                    let Some(call) = wire::to_page(&message) else {
                        continue;
                    };
                    {
                        let mut pending = lock(state);
                        if call.method == "DOM.getDocument" {
                            pending.get_document.get_or_insert(call.id);
                        }
                        if let Some(domain) = call.method.strip_suffix(".enable")
                            && !pending.enabled.iter().any(|d| d == domain)
                        {
                            pending.enabled.push(domain.to_owned());
                        }
                    }
                    post_to_ui(move || send(inspected, &call.bytes));
                }
                Frame::Ping(payload) => {
                    let _ = tx.send(Out::Pong(payload));
                }
                Frame::Close => return,
            }
        }
    }
}

/// Passes the page's messages to the frontend.
fn write_loop(
    mut stream: TcpStream,
    rx: &mpsc::Receiver<Out>,
    inspected: i32,
    state: &Arc<Mutex<Pending>>,
) {
    while let Ok(out) = rx.recv() {
        let bytes = match out {
            Out::Pong(payload) => wire::pong_frame(&payload),
            Out::Page(message) => match wire::reply_id(&message) {
                Some(INSPECT_ID) => match inspect_event(&message) {
                    Some(event) => wire::text_frame(&event),
                    None => continue,
                },
                id => {
                    let Some(own) = wire::to_frontend(&message) else {
                        continue;
                    };
                    let has_document = id.is_some_and(|id| {
                        let mut pending = lock(state);
                        let done = pending.get_document == Some(id - FRONTEND_IDS);
                        if done {
                            pending.has_document = true;
                        }
                        done && pending.inspect.is_some()
                    });
                    if has_document {
                        let state = Arc::clone(state);
                        post_to_ui(move || ask_node(inspected, &state));
                    }
                    wire::text_frame(&own)
                }
            },
        };
        if stream.write_all(&bytes).is_err() {
            break;
        }
    }
    let _ = stream.write_all(&wire::close_frame());
}

/// Asks the page for the element at the waiting point. Its reply becomes the event
/// that reveals it in the frontend. UI thread only.
fn ask_node(inspected: i32, state: &Mutex<Pending>) {
    let Some((x, y)) = lock(state).inspect.take() else {
        return;
    };
    let call = json!({
        "id": INSPECT_ID,
        "method": "DOM.getNodeForLocation",
        "params": { "x": x, "y": y, "includeUserAgentShadowDOM": false },
    });
    if let Ok(bytes) = serde_json::to_vec(&call) {
        send(inspected, &bytes);
    }
}

/// The frontend's own event for an element picked in the page, from the reply to
/// [`ask_node`].
fn inspect_event(reply: &[u8]) -> Option<Vec<u8>> {
    let value: Value = serde_json::from_slice(reply).ok()?;
    let node = value.get("result")?.get("backendNodeId")?.as_i64()?;
    serde_json::to_vec(&json!({
        "method": "Overlay.inspectNodeRequested",
        "params": { "backendNodeId": node },
    }))
    .ok()
}

/// Sends a message on the page's channel. UI thread only.
fn send(inspected: i32, message: &[u8]) {
    if let Some(host) = browsers::by_id(inspected).and_then(|b| b.host()) {
        host.send_dev_tools_message(Some(message));
    }
}

/// Starts hearing the page's channel for the frontend. UI thread only.
fn attach(inspected: i32, tx: mpsc::Sender<Out>) {
    let Some(host) = browsers::by_id(inspected).and_then(|b| b.host()) else {
        return;
    };
    let mut observer = BridgeObserver::new(tx);
    if let Some(registration) = host.add_dev_tools_message_observer(Some(&mut observer)) {
        OBSERVERS.with(|o| o.borrow_mut().insert(inspected, registration));
    }
}

/// Stops hearing the page's channel, and undoes what the frontend left on the page:
/// the domains it enabled, auto-attach, which it set to wait for the debugger, and
/// emulation. While an agent's session listens, what it needs stays on. UI thread only.
fn detach(inspected: i32, enabled: &[String]) {
    OBSERVERS.with(|o| o.borrow_mut().remove(&inspected));
    let Some(host) = browsers::by_id(inspected).and_then(|b| b.host()) else {
        return;
    };
    let agent = devtools::has_session(inspected);
    for domain in enabled {
        if agent && AGENT_DOMAINS.contains(&domain.as_str()) {
            continue;
        }
        devtools::send_once(&host, &format!("{domain}.disable"), json!({}));
    }
    devtools::send_once(&host, "Target.setAutoAttach", targets::auto_attach(agent));
    for (method, params) in CLEANUP {
        let params = serde_json::from_str(params).unwrap_or_else(|_| json!({}));
        devtools::send_once(&host, method, params);
    }
}

wrap_dev_tools_message_observer! {
    struct BridgeObserver {
        tx: mpsc::Sender<Out>,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_message(
            &self,
            _browser: Option<&mut Browser>,
            message: Option<&[u8]>,
        ) -> ::std::os::raw::c_int {
            if let Some(message) = message {
                let _ = self.tx.send(Out::Page(message.to_vec()));
            }
            // Handled here. Each observer hears every message whatever this says.
            1
        }
    }
}
