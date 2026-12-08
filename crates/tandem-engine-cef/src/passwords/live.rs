//! The password manager in live tabs: the switch, the save offers and the import.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use cef::*;
use tandem_engine::EngineError;
use tokio::sync::oneshot;

use super::wire::{self, Incoming};
use super::{ImportedLogin, SaveAnswer};
use crate::embed::{BrowserHandle, LiveBrowser, PageEvent, PageEvents, devtools, post_to_ui};

/// How long an import may wait for the store.
const ADD_TIMEOUT: Duration = Duration::from_secs(60);

/// A human tab's observer and where its offers go.
struct Watched {
    _registration: Registration,
    events: PageEvents,
}

thread_local! {
    /// Human tabs by CEF browser ID. UI thread only.
    static WATCHED: RefCell<HashMap<i32, Watched>> = RefCell::new(HashMap::new());
}

/// Imports waiting for the store, by call ID.
static WAITING: LazyLock<Mutex<HashMap<i32, oneshot::Sender<Option<usize>>>>> =
    LazyLock::new(Mutex::default);

/// Turns the password manager on in a human tab that just arrived, and sends its save
/// offers to `events`. UI thread only.
pub(crate) fn watch(live: &LiveBrowser, events: PageEvents) {
    let Some(host) = live.browser.host() else {
        return;
    };
    let mut observer = PasswordObserver::new();
    let Some(registration) = host.add_dev_tools_message_observer(Some(&mut observer)) else {
        return;
    };
    WATCHED.with(|w| {
        w.borrow_mut().insert(
            live.id(),
            Watched {
                _registration: registration,
                events,
            },
        );
    });
    send(&host, &wire::set(devtools::next_call_id(), true));
    tracing::debug!(browser = live.id(), "password manager on");
}

/// Turns the password manager off while an agent holds the tab, or on again when it
/// is handed back. Safe from any thread.
pub(crate) fn hold(browser: &BrowserHandle, held: bool) {
    browser.run_on_ui(move |live: &LiveBrowser| {
        // Only a human tab is turned back on. An agent's own tab stays off.
        let human = WATCHED.with(|w| w.borrow().contains_key(&live.id()));
        if (held || human)
            && let Some(host) = live.browser.host()
        {
            send(&host, &wire::set(devtools::next_call_id(), !held));
        }
    });
}

/// Forgets a closed browser.
pub(crate) fn forget(id: i32) {
    WATCHED.with(|w| w.borrow_mut().remove(&id));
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

/// Adds `logins` to the profile's password store, through any human tab. Returns how
/// many the store took.
///
/// # Errors
///
/// [`EngineError::Closed`] with no human tab open, and [`EngineError::Unsupported`]
/// when the store refused them or this CEF lacks patch 0008.
pub async fn add_logins(logins: Vec<ImportedLogin>) -> Result<usize, EngineError> {
    let id = devtools::next_call_id();
    let (tx, rx) = oneshot::channel();
    WAITING
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(id, tx);
    let posted = post_to_ui(move || {
        let message = wire::add_logins(id, &logins);
        drop(logins);
        let host = WATCHED
            .with(|w| w.borrow().keys().copied().collect::<Vec<_>>())
            .into_iter()
            .filter_map(|id| {
                crate::browsers::all()
                    .into_iter()
                    .find(|b| b.identifier() == id)
            })
            .find_map(|browser| browser.host());
        match host {
            Some(host) => send(&host, &message),
            None => finish(id, None),
        }
    });
    if !posted {
        finish(id, None);
    }
    let added = tokio::time::timeout(ADD_TIMEOUT, rx)
        .await
        .map_err(|_| EngineError::Unsupported {
            what: "the password store did not answer".to_owned(),
        })?
        .map_err(|_| EngineError::Closed)?;
    added.ok_or_else(|| EngineError::Unsupported {
        what: "the password store took no logins".to_owned(),
    })
}

fn finish(id: i32, added: Option<usize>) {
    let waiter = WAITING
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&id);
    if let Some(waiter) = waiter {
        let _ = waiter.send(added);
    }
}

fn send(host: &BrowserHost, message: &[u8]) {
    host.send_dev_tools_message(Some(message));
}

fn on_message(browser: i32, message: &[u8]) {
    match wire::read(message) {
        Some(Incoming::Offered(offer)) => {
            let events = WATCHED.with(|w| w.borrow().get(&browser).map(|w| w.events.clone()));
            if let Some(events) = events {
                tracing::info!(browser, update = offer.update, "password save offered");
                events(PageEvent::PasswordSaveOffered(offer));
            }
        }
        Some(Incoming::Reply { id, added }) => finish(id, added),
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
