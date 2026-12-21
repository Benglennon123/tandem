//! In-process DevTools for an embedded page.
//!
//! Calls go out through the browser host's `send_dev_tools_message`. A message
//! observer, added the first time an agent asks for a page's [`DevTools`], hands
//! replies back to their callers and fans events out to subscribers. Human tabs get no
//! observer of this kind, only the password manager's (see [`crate::passwords`]), and a
//! tab an agent took loses its observer when it is given back (see [`release`]). Everything is keyed by CEF browser ID, and forgotten when the
//! browser closes, which fails any call still waiting.
//!
//! A page's cross-site frames run in their own processes. Once auto-attach is on,
//! each attaches as a child session on the same observer, and [`crate::targets`]
//! keeps track of them. A [`DevTools`] for a frame sends its calls to that session.
//!
//! Each page with an observer keeps a [`Journal`] of its console messages and
//! requests, fed from its `Network` events here and from CEF's console callback
//! through [`console`]. It goes with the observer.
//!
//! Messages are parsed on a thread of their own, in the order they came, so a large
//! reply never holds up the UI thread. Only this crate sees protocol JSON. The wire
//! format is in [`crate::cdp`].

use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};

use cef::*;
use serde_json::Value;
use tandem_engine::{EngineError, HumanHold};
use tokio::sync::{broadcast, oneshot};

use super::{BrowserHandle, post_to_ui};
use crate::agent::journal::{Console, Journal};
use crate::cdp::{self, Incoming};
use crate::targets::{self, FrameTarget, Targets};

pub(crate) use crate::cdp::Event;

/// How long a call may wait for its reply.
const CALL_TIMEOUT: Duration = Duration::from_secs(15);

/// Events a slow subscriber may fall behind by before it misses some.
const EVENT_BACKLOG: usize = 1024;

/// One page's observer and the calls waiting on it.
struct Session {
    /// Keeps the observer added. Dropping it removes the observer.
    _registration: Registration,
    pending: HashMap<i32, oneshot::Sender<Result<Value, String>>>,
    events: broadcast::Sender<Event>,
    /// The page's out-of-process frames.
    targets: Targets,
    /// The page's console messages and requests.
    journal: Journal,
    /// Whether the human has the page, so nothing is kept in the journal.
    hold: Option<HumanHold>,
}

impl Session {
    fn is_private(&self) -> bool {
        self.hold.as_ref().is_some_and(HumanHold::is_private)
    }
}

/// Every page with an observer, by browser ID.
static SESSIONS: LazyLock<Mutex<HashMap<i32, Session>>> = LazyLock::new(Mutex::default);

/// IDs for calls. Unique across pages, which keeps replies easy to trace in logs.
static NEXT_ID: AtomicI32 = AtomicI32::new(1);

/// Whether an agent's session listens on the page's channel now.
pub(crate) fn has_session(browser: i32) -> bool {
    sessions().contains_key(&browser)
}

/// A new call ID, for other modules that send calls on the same observer channel.
pub(crate) fn next_call_id() -> i32 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

fn sessions() -> MutexGuard<'static, HashMap<i32, Session>> {
    SESSIONS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// DevTools for one page, or for one of its out-of-process frames. Cheap to clone.
/// Any thread may call it.
#[derive(Debug, Clone)]
pub(crate) struct DevTools {
    browser: BrowserHandle,
    id: i32,
    /// The frame's child session. `None` for the page.
    session: Option<String>,
}

impl DevTools {
    /// Adds the page's observer if it has none yet.
    pub(crate) async fn attach(browser: BrowserHandle) -> Result<Self, EngineError> {
        let hold = crate::prompts::owner_of(&browser.owner).map(|owner| owner.hold);
        let id = browser
            .call(move |live| {
                let id = live.id();
                let mut all = sessions();
                if let Some(session) = all.get_mut(&id) {
                    // A capture may have added it before an agent had the page.
                    session.hold = hold;
                    return Some(id);
                }
                let host = live.browser.host()?;
                let mut observer = PageObserver::new();
                let registration = host.add_dev_tools_message_observer(Some(&mut observer))?;
                all.insert(
                    id,
                    Session {
                        _registration: registration,
                        pending: HashMap::new(),
                        events: broadcast::channel(EVENT_BACKLOG).0,
                        targets: Targets::default(),
                        journal: Journal::default(),
                        hold,
                    },
                );
                tracing::debug!(browser = id, "devtools attached");
                Some(id)
            })
            .await?
            .ok_or(EngineError::Closed)?;
        Ok(Self {
            browser,
            id,
            session: None,
        })
    }

    /// The same page's DevTools, aimed at a frame's child session, or at the page for
    /// `None`.
    pub(crate) fn at(&self, session: Option<String>) -> Self {
        Self {
            session,
            ..self.clone()
        }
    }

    /// The child session this calls, if it is a frame's.
    pub(crate) fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }

    /// The page's out-of-process frames attached so far, parents first.
    pub(crate) fn frames(&self) -> Vec<FrameTarget> {
        sessions()
            .get(&self.id)
            .map(|s| s.targets.all())
            .unwrap_or_default()
    }

    /// Calls `method` and waits for its result. Key, text and drag input goes to the
    /// page, anything else to this frame's session (see [`cdp::session_for`]).
    pub(crate) async fn call(&self, method: &str, params: Value) -> Result<Value, EngineError> {
        let session = cdp::session_for(method, self.session.as_deref());
        let call = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        sessions()
            .get_mut(&self.id)
            .ok_or(EngineError::Closed)?
            .pending
            .insert(call, tx);
        let message = cdp::encode(call, method, params, session);
        let sent = self
            .browser
            .call(move |live| {
                live.browser
                    .host()
                    .is_some_and(|host| host.send_dev_tools_message(Some(&message)) != 0)
            })
            .await;
        if !matches!(sent, Ok(true)) {
            self.forget_call(call);
            return Err(sent.err().unwrap_or(EngineError::Closed));
        }
        tracing::debug!(browser = self.id, call, method, "devtools call sent");
        let sent_at = Instant::now();
        match tokio::time::timeout(CALL_TIMEOUT, rx).await {
            Ok(Ok(Ok(result))) => {
                let elapsed_us = u64::try_from(sent_at.elapsed().as_micros()).unwrap_or(u64::MAX);
                tracing::debug!(
                    browser = self.id,
                    call,
                    method,
                    elapsed_us,
                    "devtools call answered"
                );
                Ok(result)
            }
            Ok(Ok(Err(message))) => Err(EngineError::Script(format!("{method}: {message}"))),
            Ok(Err(_)) => Err(EngineError::Closed),
            Err(_) => {
                self.forget_call(call);
                Err(EngineError::Timeout(format!("devtools {method}")))
            }
        }
    }

    /// Events from now on. Subscribe before the call that causes them.
    pub(crate) fn events(&self) -> Result<broadcast::Receiver<Event>, EngineError> {
        sessions()
            .get(&self.id)
            .map(|s| s.events.subscribe())
            .ok_or(EngineError::Closed)
    }

    /// Reads the page's journal of console messages and requests.
    pub(crate) fn journal<R>(
        &self,
        read: impl FnOnce(&mut Journal) -> R,
    ) -> Result<R, EngineError> {
        sessions()
            .get_mut(&self.id)
            .map(|s| read(&mut s.journal))
            .ok_or(EngineError::Closed)
    }

    fn forget_call(&self, call: i32) {
        if let Some(session) = sessions().get_mut(&self.id) {
            session.pending.remove(&call);
        }
    }
}

/// What an agent turns on that a human's page must not keep once it is given back.
const RELEASE: &[(&str, &str)] = &[
    ("Emulation.setFocusEmulationEnabled", r#"{"enabled":false}"#),
    ("Input.setInterceptDrags", r#"{"enabled":false}"#),
    ("Page.setLifecycleEventsEnabled", r#"{"enabled":false}"#),
    ("Accessibility.disable", "null"),
    ("DOM.disable", "null"),
    ("Network.disable", "null"),
    ("Performance.disable", "null"),
    ("Page.disable", "null"),
];

/// Turns off auto-attach and detaches the page's frame sessions, children first, so
/// their domains go with them. Runs on the UI thread with the page's host.
fn detach_frames(id: i32, host: &BrowserHost) {
    let children = sessions()
        .get(&id)
        .map(|s| s.targets.sessions())
        .unwrap_or_default();
    let mut calls = vec![("Target.setAutoAttach", targets::auto_attach(false))];
    calls.extend(children.into_iter().map(|s| {
        (
            "Target.detachFromTarget",
            serde_json::json!({ "sessionId": s }),
        )
    }));
    for (method, params) in calls {
        let call = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        host.send_dev_tools_message(Some(&cdp::encode(call, method, params, None)));
    }
}

/// Sends one call and drops its reply. It adds no observer, so a human's page
/// gets no DevTools session of the kind agents use. Runs on the UI thread.
pub(crate) fn send_once(host: &BrowserHost, method: &str, params: Value) {
    send_once_to(host, method, params, None);
}

/// Sends one call to a frame's session, or the page's for `None`, and ignores its
/// reply.
pub(crate) fn send_once_to(host: &BrowserHost, method: &str, params: Value, session: Option<&str>) {
    let call = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    host.send_dev_tools_message(Some(&cdp::encode(call, method, params, session)));
}

/// Hands a page an agent drove to the human: it names no agent any more, and
/// what the agent turned on is turned off before its observer goes. Safe from any
/// thread. The replies are not awaited.
pub(crate) fn release(browser: &BrowserHandle) {
    *browser.owner.lock().unwrap_or_else(PoisonError::into_inner) = None;
    crate::link_ahead::browser::hold(browser, false);
    crate::passwords::follow_owner(browser);
    crate::fedcm::follow_owner(browser);
    crate::passkey_gate::follow_owner(browser);
    let slot = browser.slot.clone();
    post_to_ui(move || {
        slot.run(|live| {
            let id = live.id();
            if let Some(host) = live.browser.host() {
                detach_frames(id, &host);
                for (method, params) in RELEASE {
                    let params = serde_json::from_str(params).unwrap_or(Value::Null);
                    let call = NEXT_ID.fetch_add(1, Ordering::Relaxed);
                    let message = cdp::encode(call, method, params, None);
                    host.send_dev_tools_message(Some(&message));
                }
            }
            forget(id);
            tracing::debug!(browser = id, "page given back to the human");
        });
    });
}

/// Removes the page's message observer after a frame capture, unless an agent
/// took the page meanwhile and now uses it. A capture sends no protocol message,
/// so there is nothing to turn off. Safe from any thread.
pub(crate) fn unobserve(browser: &BrowserHandle) {
    let slot = browser.slot.clone();
    let owner = browser.owner.clone();
    post_to_ui(move || {
        let owned = owner.lock().map(|o| o.is_some()).unwrap_or(true);
        if !owned {
            slot.run(|live| forget(live.id()));
        }
    });
}

/// Keeps a console message of a page an agent drives. A page with no observer, such
/// as a human's, keeps nothing, and so does an agent's while the human has it. Runs on the UI thread.
pub(crate) fn console(browser: i32, message: Console) {
    if let Some(session) = sessions().get_mut(&browser) {
        if session.is_private() {
            session.journal.skipped();
        } else {
            session.journal.console(message);
        }
    }
}

/// The browser closed. Fails its waiting calls and ends its event streams.
pub(crate) fn forget(browser: i32) {
    if sessions().remove(&browser).is_some() {
        tracing::debug!(browser, "devtools detached");
    }
}

/// Messages over this size log how long they took to parse.
const LARGE_MESSAGE: usize = 1 << 20;

/// The parse thread's queue. Messages wait here in the order Chromium sent them.
static QUEUE: LazyLock<Option<Queue>> = LazyLock::new(start_parser);

/// Sends a browser's message to the parse thread.
type Queue = mpsc::Sender<(i32, Vec<u8>)>;

/// Starts the thread that parses messages and hands them out. A snapshot of a long
/// page is a reply of tens of megabytes, and parsing it on the UI thread would hold
/// up the human's frames. One thread keeps every page's messages in order.
fn start_parser() -> Option<Queue> {
    let (tx, rx) = mpsc::channel::<(i32, Vec<u8>)>();
    let spawned = std::thread::Builder::new()
        .name("tandem-devtools".to_owned())
        .spawn(move || {
            for (browser, message) in rx {
                deliver(browser, &message);
            }
        });
    match spawned {
        Ok(_) => Some(tx),
        Err(error) => {
            tracing::warn!(%error, "devtools parse thread not started. parsing on the UI thread");
            None
        }
    }
}

/// Queues one message from the page for the parse thread. Runs on the UI thread,
/// which only copies it.
fn queue(browser: i32, message: &[u8]) {
    let Some(tx) = QUEUE.as_ref() else {
        deliver(browser, message);
        return;
    };
    if let Err(mpsc::SendError((browser, message))) = tx.send((browser, message.to_vec())) {
        deliver(browser, &message);
    }
}

/// Hands one message from the page to whoever waits for it.
fn deliver(browser: i32, message: &[u8]) {
    let started = Instant::now();
    let Some(incoming) = cdp::parse(message) else {
        return;
    };
    if message.len() > LARGE_MESSAGE {
        let parse_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        tracing::debug!(
            target: "tandem::perf",
            what = "devtools parse",
            browser,
            bytes = message.len(),
            elapsed_us = parse_us,
            "timed"
        );
    }
    let mut all = sessions();
    let Some(session) = all.get_mut(&browser) else {
        return;
    };
    match incoming {
        Incoming::Reply { id, result } => {
            if let Some(waiter) = session.pending.remove(&id) {
                let _ = waiter.send(result);
            }
        }
        Incoming::Event(event) => {
            session.targets.apply(&event);
            let (method, params) = (&event.method, &event.params);
            if session.is_private() {
                session
                    .journal
                    .skip(method, params, event.session.as_deref());
            } else {
                session
                    .journal
                    .apply(method, params, event.session.as_deref());
            }
            // No subscribers is fine: nobody is waiting for this kind of event.
            let _ = session.events.send(event);
        }
    }
}

wrap_dev_tools_message_observer! {
    struct PageObserver;

    impl DevToolsMessageObserver {
        fn on_dev_tools_message(
            &self,
            browser: Option<&mut Browser>,
            message: Option<&[u8]>,
        ) -> ::std::os::raw::c_int {
            if let (Some(browser), Some(message)) = (browser, message) {
                queue(browser.identifier(), message);
            }
            // Handled here, so CEF does not split it into the narrower callbacks.
            1
        }
    }
}
