//! In-process DevTools for an embedded page.
//!
//! Calls go out through the browser host's `send_dev_tools_message`. A message
//! observer, added the first time an agent asks for a page's [`DevTools`], hands
//! replies back to their callers and fans events out to subscribers. Human tabs never
//! get an observer, and a tab an agent took loses its observer when it is given back
//! (see [`release`]). Everything is keyed by CEF browser ID, and forgotten when the
//! browser closes, which fails any call still waiting.
//!
//! A page's cross-site frames run in their own processes. Once auto-attach is on,
//! each attaches as a child session on the same observer, and [`crate::targets`]
//! keeps track of them. A [`DevTools`] for a frame sends its calls to that session.
//!
//! Only this crate sees protocol JSON. The wire format is in [`crate::cdp`].

use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use cef::*;
use serde_json::Value;
use tandem_engine::EngineError;
use tokio::sync::{broadcast, oneshot};

use super::{BrowserHandle, post_to_ui};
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
}

/// Every page with an observer, by browser ID.
static SESSIONS: LazyLock<Mutex<HashMap<i32, Session>>> = LazyLock::new(Mutex::default);

/// IDs for calls. Unique across pages, which keeps replies easy to trace in logs.
static NEXT_ID: AtomicI32 = AtomicI32::new(1);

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
        let id = browser
            .call(|live| {
                let id = live.id();
                let mut all = sessions();
                if all.contains_key(&id) {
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

    /// Calls `method` and waits for its result. Input goes to the page, anything else
    /// to this frame's session (see [`cdp::session_for`]).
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
        match tokio::time::timeout(CALL_TIMEOUT, rx).await {
            Ok(Ok(Ok(result))) => Ok(result),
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

/// Gives a page an agent took back to the human: it names no agent any more, and
/// what the agent turned on is turned off before its observer goes. Safe from any
/// thread. The replies are not awaited.
pub(crate) fn release(browser: &BrowserHandle) {
    *browser.owner.lock().unwrap_or_else(PoisonError::into_inner) = None;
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

/// The browser closed. Fails its waiting calls and ends its event streams.
pub(crate) fn forget(browser: i32) {
    if sessions().remove(&browser).is_some() {
        tracing::debug!(browser, "devtools detached");
    }
}

/// Hands one message from the page to whoever waits for it.
fn deliver(browser: i32, message: &[u8]) {
    let Some(incoming) = cdp::parse(message) else {
        return;
    };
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
                deliver(browser.identifier(), message);
            }
            // Handled here, so CEF does not split it into the narrower callbacks.
            1
        }
    }
}
