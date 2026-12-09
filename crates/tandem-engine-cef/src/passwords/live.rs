//! The password manager in live tabs: the switch, the save offers and the import.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, AtomicU8, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use cef::*;
use tandem_engine::EngineError;
use tokio::sync::oneshot;

use super::wire::{self, Incoming};
use super::{Added, ImportedLogin, SaveAnswer};
use crate::embed::{BrowserHandle, LiveBrowser, PageEvent, PageEvents, devtools, post_to_ui};

/// How long an import may wait for the store.
const ADD_TIMEOUT: Duration = Duration::from_secs(60);

/// A tab that can belong to the human.
struct Tab {
    /// Where its save offers go.
    events: PageEvents,
    /// A private tab. Its profile keeps nothing, so no import goes through it.
    private: bool,
    /// The observer for its offers, while the password manager is on.
    on: Option<Registration>,
}

thread_local! {
    /// The human's tabs, and agents' tabs that may become the human's, by CEF browser
    /// ID. UI thread only.
    static TABS: RefCell<HashMap<i32, Tab>> = RefCell::new(HashMap::new());
}

/// Imports waiting for the store, by call ID.
static WAITING: LazyLock<Mutex<HashMap<i32, oneshot::Sender<Option<Added>>>>> =
    LazyLock::new(Mutex::default);

/// No call was answered yet.
const UNKNOWN: u8 = 0;
/// This CEF has the patch.
const PATCHED: u8 = 1;
/// This CEF answered a call with an error: it lacks the patch.
const UNPATCHED: u8 = 2;

/// Whether this CEF answers the password calls. A CEF without the patch would hand
/// each call to DevTools, which opens a session in the page's process and sends the
/// call there. So after its first error nothing more is sent, and an import, which
/// carries passwords, is sent only once a call was answered.
static CEF: AtomicU8 = AtomicU8::new(UNKNOWN);

/// The last call that turned the password manager on. Its reply tells which CEF this
/// is: other callers' replies pass the same observer, and their errors mean nothing
/// here.
static PROBE: AtomicI32 = AtomicI32::new(0);

/// A tab arrived. Turns the password manager on if it is the human's, and sends its
/// save offers to `events`. A tab an agent opened stays off until the agent gives it
/// to the human. UI thread only.
pub(crate) fn arrived(live: &LiveBrowser, events: PageEvents, private: bool, owned: bool) {
    TABS.with(|t| {
        t.borrow_mut().insert(
            live.id(),
            Tab {
                events,
                private,
                on: None,
            },
        );
    });
    if !owned {
        turn_on(live);
    }
}

/// Turns the password manager on in a tab [`arrived`] knows. UI thread only.
fn turn_on(live: &LiveBrowser) {
    if !super::enabled() || CEF.load(Ordering::Relaxed) == UNPATCHED {
        return;
    }
    let Some(host) = live.browser.host() else {
        return;
    };
    let known = TABS.with(|t| {
        let mut tabs = t.borrow_mut();
        let Some(tab) = tabs.get_mut(&live.id()) else {
            return false;
        };
        if tab.on.is_none() {
            let mut observer = PasswordObserver::new();
            tab.on = host.add_dev_tools_message_observer(Some(&mut observer));
        }
        tab.on.is_some()
    });
    if known {
        let id = devtools::next_call_id();
        PROBE.store(id, Ordering::Relaxed);
        send(&host, &wire::set(id, true));
        tracing::debug!(browser = live.id(), "password manager on");
    }
}

/// Turns the password manager off while an agent holds the tab, or on again when the
/// tab goes to the human. Off also takes back what the tab's pages already hold: see
/// the module docs. Safe from any thread.
pub(crate) fn hold(browser: &BrowserHandle, held: bool) {
    browser.run_on_ui(move |live: &LiveBrowser| {
        if !held {
            turn_on(live);
            return;
        }
        // The observer goes first, so none of the agent's DevTools traffic is read.
        TABS.with(|t| {
            if let Some(tab) = t.borrow_mut().get_mut(&live.id()) {
                tab.on = None;
            }
        });
        if CEF.load(Ordering::Relaxed) != UNPATCHED
            && let Some(host) = live.browser.host()
        {
            send(&host, &wire::set(devtools::next_call_id(), false));
        }
    });
}

/// Forgets a closed browser.
pub(crate) fn forget(id: i32) {
    TABS.with(|t| t.borrow_mut().remove(&id));
}

/// Answers save offer `offer` in `live`'s tab. UI thread only.
pub fn answer(live: &LiveBrowser, offer: i32, answer: SaveAnswer) {
    if let Some(host) = live.browser.host() {
        send(
            &host,
            &wire::answer(devtools::next_call_id(), offer, answer),
        );
    }
}

/// A tab an import can go through: the password manager is on, and the tab is in the
/// Default profile, which uses Chromium's global request context. Never a private
/// tab or a named profile's, so an import always lands in the same store.
fn import_host() -> Option<BrowserHost> {
    let candidates: Vec<i32> = TABS.with(|t| {
        t.borrow()
            .iter()
            .filter(|(_, tab)| tab.on.is_some() && !tab.private)
            .map(|(id, _)| *id)
            .collect()
    });
    crate::browsers::all()
        .into_iter()
        .filter(|b| candidates.contains(&b.identifier()))
        .filter_map(|b| b.host())
        .find(|host| host.request_context().is_some_and(|c| c.is_global() != 0))
}

/// Adds `logins` to the Default profile's password store, through one of the human's
/// tabs. A login the store already holds for the same site and username is left as
/// it is. Returns how many the store took and how many it skipped.
///
/// # Errors
///
/// [`EngineError::Closed`] with no tab of the human's open in the Default profile,
/// and [`EngineError::Unsupported`] when passwords are off, the store refused them
/// or this CEF lacks patch 0012. The logins are sent only to a CEF that has answered a password call.
pub async fn add_logins(logins: Vec<ImportedLogin>) -> Result<Added, EngineError> {
    if !super::enabled() {
        return Err(EngineError::Unsupported {
            what: "passwords are off".to_owned(),
        });
    }
    if CEF.load(Ordering::Relaxed) != PATCHED {
        return Err(EngineError::Unsupported {
            what: "this CEF has no password store patch".to_owned(),
        });
    }
    let id = devtools::next_call_id();
    let (tx, rx) = oneshot::channel();
    waiting().insert(id, tx);
    let posted = post_to_ui(move || {
        let Some(host) = import_host() else {
            drop(waiting().remove(&id));
            return;
        };
        let message = wire::add_logins(id, &logins);
        drop(logins);
        send(&host, &message);
    });
    if !posted {
        drop(waiting().remove(&id));
    }
    let added = match tokio::time::timeout(ADD_TIMEOUT, rx).await {
        Ok(added) => added.map_err(|_| EngineError::Closed)?,
        Err(_) => {
            drop(waiting().remove(&id));
            return Err(EngineError::Unsupported {
                what: "the password store did not answer".to_owned(),
            });
        }
    };
    added.ok_or_else(|| EngineError::Unsupported {
        what: "the password store took no logins".to_owned(),
    })
}

fn waiting() -> std::sync::MutexGuard<'static, HashMap<i32, oneshot::Sender<Option<Added>>>> {
    WAITING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a reply is worth parsing: one of ours may be on its way.
fn expects_reply() -> bool {
    CEF.load(Ordering::Relaxed) == UNKNOWN || !waiting().is_empty()
}

fn on_reply(id: i32, result: Option<wire::Reply>) {
    match result {
        Some(reply) if reply.passwords.is_some() => {
            CEF.store(PATCHED, Ordering::Relaxed);
        }
        // The patch never answers this call with an error. DevTools does, when it
        // knows no such method.
        None if id == PROBE.load(Ordering::Relaxed)
            && CEF
                .compare_exchange(UNKNOWN, UNPATCHED, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok() =>
        {
            tracing::warn!("this CEF lacks the passwords patch. Passwords are off");
        }
        _ => {}
    }
    if let Some(waiter) = waiting().remove(&id) {
        let added = result.and_then(|r| {
            r.added.map(|added| Added {
                added,
                skipped: r.skipped,
            })
        });
        let _ = waiter.send(added);
    }
}

fn send(host: &BrowserHost, message: &[u8]) {
    host.send_dev_tools_message(Some(message));
}

fn on_message(browser: i32, message: &[u8]) {
    let ours = wire::is_offer(message) || (wire::is_reply(message) && expects_reply());
    if !ours {
        return;
    }
    match wire::read(message) {
        Some(Incoming::Offered(offer)) => {
            let events = TABS.with(|t| t.borrow().get(&browser).map(|t| t.events.clone()));
            if let Some(events) = events {
                tracing::info!(browser, update = offer.update, "password save offered");
                events(PageEvent::PasswordSaveOffered(offer));
            }
        }
        Some(Incoming::Reply { id, result }) => on_reply(id, result),
        None => {}
    }
}

wrap_dev_tools_message_observer! {
    struct PasswordObserver;

    impl DevToolsMessageObserver {
        fn on_dev_tools_message(
            &self,
            browser: Option<&mut Browser>,
            message: Option<&[u8]>,
        ) -> ::std::os::raw::c_int {
            if let (Some(browser), Some(message)) = (browser, message) {
                on_message(browser.identifier(), message);
            }
            1
        }
    }
}
