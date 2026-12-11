//! The password manager in live tabs: the switch, the save offers and the import.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, AtomicU8, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use cef::*;
use tandem_engine::EngineError;
use tokio::sync::oneshot;

use super::carrier::Carrier;
use super::wire::{self, Incoming};
use super::{Added, ImportedLogin, SaveAnswer};
use crate::embed::{BrowserHandle, LiveBrowser, PageEvent, PageEvents, devtools};

/// How long an import may wait for the store.
const ADD_TIMEOUT: Duration = Duration::from_secs(60);

/// How long an import or the passwords page may wait for its hidden page, and for that
/// page's first answer.
pub(super) const OPEN_TIMEOUT: Duration = Duration::from_secs(15);

/// A tab that can belong to the human.
struct Tab {
    /// Where its save offers go.
    events: PageEvents,
    /// The observer for its offers, while the password manager is on.
    on: Option<Registration>,
}

thread_local! {
    /// The human's tabs, and agents' tabs that may become the human's, by CEF browser
    /// ID. UI thread only.
    static TABS: RefCell<HashMap<i32, Tab>> = RefCell::new(HashMap::new());
}

/// An import's calls waiting for a reply, by call ID.
static WAITING: LazyLock<Mutex<Waiting>> = LazyLock::new(Mutex::default);

/// Who waits for each call's reply. `None` is an error reply.
type Waiting = HashMap<i32, oneshot::Sender<Option<wire::Reply>>>;

/// No call was answered yet.
const UNKNOWN: u8 = 0;
/// This CEF has the patch.
const PATCHED: u8 = 1;
/// This CEF answered a call with an error: it lacks the patch.
const UNPATCHED: u8 = 2;

/// Whether this CEF answers the password calls. A CEF without the patch would hand
/// each call to DevTools, which opens a session in the page's process and sends the
/// call there. So after its first error nothing more is sent, and an import, which
/// carries passwords, first asks for an answer of its own.
static CEF: AtomicU8 = AtomicU8::new(UNKNOWN);

/// The last call that turned the password manager on. Its reply tells which CEF this
/// is: other callers' replies pass the same observer, and their errors mean nothing
/// here.
static PROBE: AtomicI32 = AtomicI32::new(0);

/// A tab arrived. Turns the password manager on if it is the human's, and sends its
/// save offers to `events`. A tab an agent opened stays off until the agent gives it
/// to the human. UI thread only.
pub(crate) fn arrived(live: &LiveBrowser, events: PageEvents, owned: bool) {
    TABS.with(|t| {
        t.borrow_mut().insert(live.id(), Tab { events, on: None });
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
    // A space's profile has a password store of its own, which no import reaches and no
    // passwords page lists. Off there until every space shares Default's. See ADR 0018.
    let in_space = host.request_context().is_none_or(|context| {
        let path = CefString::from(&context.cache_path()).to_string();
        crate::profile_dirs::is_named(std::path::Path::new(&path))
    });
    if in_space {
        return;
    }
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
/// tab goes to the human. Call after each change of owner. The owner is read here on
/// the UI thread, not passed in, so a hand back that races another agent's take never
/// leaves it on in a tab an agent drives. Off also takes back what the tab's pages
/// already hold: see the module docs. Safe from any thread.
pub(crate) fn follow_owner(browser: &BrowserHandle) {
    let handle = browser.clone();
    browser.run_on_ui(move |live: &LiveBrowser| {
        if !handle.is_owned() {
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

/// Adds `logins` to the Default profile's password store, through a hidden page of
/// its own. See [`super::carrier`]. A login the store already holds for the same site
/// and username is left as it is. Returns how many the store took and how many it
/// skipped.
///
/// # Errors
///
/// [`EngineError::Closed`] when CEF is not running or the page closed, and
/// [`EngineError::Unsupported`] when passwords are off, the store refused them or
/// this CEF lacks patch 0012. The logins are sent only once this CEF has answered a
/// password call on the same page.
pub async fn add_logins(logins: Vec<ImportedLogin>) -> Result<Added, EngineError> {
    if !super::enabled() {
        return Err(unsupported("passwords are off"));
    }
    if CEF.load(Ordering::Relaxed) == UNPATCHED {
        return Err(unsupported(NO_PATCH));
    }
    let carrier = Carrier::open(OPEN_TIMEOUT).await?;
    check(&carrier).await?;
    let reply = call(&carrier, ADD_TIMEOUT, move |id| {
        wire::add_logins(id, &logins)
    })
    .await?;
    reply
        .and_then(|r| {
            r.added.map(|added| Added {
                added,
                skipped: r.skipped,
            })
        })
        .ok_or_else(|| unsupported("the password store took no logins"))
}

/// Fails unless this CEF answers a password call on `carrier`'s page.
pub(super) async fn check(carrier: &Carrier) -> Result<(), EngineError> {
    if !super::enabled() {
        return Err(unsupported("passwords are off"));
    }
    let answered = call(carrier, OPEN_TIMEOUT, |id| wire::set(id, true)).await?;
    if answered.and_then(|r| r.passwords) != Some(true) {
        return Err(unsupported(NO_PATCH));
    }
    Ok(())
}

/// What an import says on a CEF without patch 0012.
const NO_PATCH: &str = "this CEF has no password store patch";

pub(super) fn unsupported(what: &str) -> EngineError {
    EngineError::Unsupported {
        what: what.to_owned(),
    }
}

/// Sends the message `message` builds for a call ID through `carrier`, and waits for
/// its reply. `None` is an error reply.
async fn call<M: AsRef<[u8]>>(
    carrier: &Carrier,
    within: Duration,
    message: impl FnOnce(i32) -> M + Send + 'static,
) -> Result<Option<wire::Reply>, EngineError> {
    let id = devtools::next_call_id();
    let (tx, rx) = oneshot::channel();
    waiting().insert(id, tx);
    if !carrier.with_host(move |host| send(host, message(id).as_ref())) {
        waiting().remove(&id);
        return Err(EngineError::Closed);
    }
    let reply = tokio::time::timeout(within, rx).await;
    waiting().remove(&id);
    match reply {
        Ok(reply) => reply.map_err(|_| EngineError::Closed),
        Err(_) => Err(unsupported("the password store did not answer")),
    }
}

fn waiting() -> std::sync::MutexGuard<'static, Waiting> {
    WAITING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a reply is worth parsing: one of ours may be on its way.
fn expects_reply() -> bool {
    CEF.load(Ordering::Relaxed) == UNKNOWN || !waiting().is_empty()
}

fn on_reply(id: i32, result: Option<wire::Reply>) {
    match result {
        Some(ref reply) if reply.passwords.is_some() => {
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
        let _ = waiter.send(result);
    }
}

pub(super) fn send(host: &BrowserHost, message: &[u8]) {
    host.send_dev_tools_message(Some(message));
}

fn on_message(browser: i32, message: &[u8]) {
    if super::book::deliver(message) {
        return;
    }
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
