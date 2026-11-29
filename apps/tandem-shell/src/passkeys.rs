//! Passkeys through the macOS system manager. See ADR 0011.
//!
//! The engine forwards each page's WebAuthn request here. We refuse it while an agent
//! drives the tab, check it with `tandem-passkeys`, and run it in the system passkey
//! sheet over the browser window. Keys never leave iCloud Keychain.
//!
//! Passkeys are on only when the app is signed with Apple's browser passkey
//! entitlement. `TANDEM_PASSKEYS=1` turns the bridge on anyway, for development.
//! Requests then reach this module but fail with `NotAllowedError` before the system
//! is asked, since an unentitled call never completes. Runs on the main thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use objc2::MainThreadMarker;
use tandem_core::{Control, TabId};
use tandem_engine_cef::passkeys::{self, PasskeyHost, PasskeyKey, PasskeyRequest};
use tandem_passkeys::system::{self, Handle};
use tandem_passkeys::{Ceremony, Kind, PasskeysError};

use crate::chrome;

/// The app is signed with the passkey entitlement.
static ENTITLED: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Which tab each embedded browser shows.
    static TABS: RefCell<HashMap<i32, TabId>> = RefCell::new(HashMap::new());
    /// Ceremonies in the system sheet, so the page can cancel them.
    static RUNNING: RefCell<HashMap<PasskeyKey, Handle>> = RefCell::new(HashMap::new());
}

/// Turns passkeys on if this build may use them. Call from CEF's ready hook, before
/// the first tab opens.
pub(crate) fn install() {
    let entitled = system::entitled();
    ENTITLED.store(entitled, Ordering::Relaxed);
    let forced = std::env::var("TANDEM_PASSKEYS").is_ok_and(|v| v == "1");
    if !entitled && !forced {
        tracing::info!(
            entitlement = system::ENTITLEMENT,
            "passkeys off. the app is not signed with the browser passkey entitlement"
        );
        return;
    }
    tracing::info!(entitled, "passkeys on");
    passkeys::install(Rc::new(Host));
}

/// Remembers which tab a browser belongs to.
pub(crate) fn track(browser: i32, tab: TabId) {
    TABS.with(|t| t.borrow_mut().insert(browser, tab));
}

/// Forgets a closed tab's browser.
pub(crate) fn untrack(tab: TabId) {
    TABS.with(|t| t.borrow_mut().retain(|_, v| *v != tab));
}

/// True when the human may run a passkey ceremony in this browser: a tab with no
/// agent, or one the human controls now. Agents ask for the human with
/// `tandem.requestHuman` instead.
fn human_may_sign_in(tab: TabId) -> bool {
    chrome::with_tab(tab, |chrome| {
        chrome
            .browser()
            .and_then(|b| b.tab(tab).cloned())
            .is_some_and(|tab| tab.agent.is_none_or(|a| a.control != Control::Agent))
    })
    .unwrap_or(false)
}

fn fail(key: &PasskeyKey, error: &PasskeysError) {
    passkeys::reply(key, Err(error.to_json()));
}

struct Host;

impl PasskeyHost for Host {
    fn start(&self, request: PasskeyRequest) {
        let PasskeyRequest {
            key,
            kind,
            options,
            frame_url,
            top_url,
        } = request;
        let tab = TABS.with(|t| t.borrow().get(&key.browser()).copied());
        let Some(tab) = tab.filter(|tab| human_may_sign_in(*tab)) else {
            tracing::info!(
                browser = key.browser(),
                "passkey refused. an agent drives this tab"
            );
            let error = PasskeysError::NotAllowed(
                "agents cannot use passkeys. Ask the human with tandem.requestHuman".into(),
            );
            return fail(&key, &error);
        };
        let kind_name = kind.clone();
        let Some(kind) = Kind::parse(&kind) else {
            return fail(&key, &PasskeysError::Type("unknown request".into()));
        };
        let ceremony = match Ceremony::prepare(kind, &options, &frame_url, &top_url) {
            Ok(ceremony) => ceremony,
            Err(error) => return fail(&key, &error),
        };
        tracing::info!(rp = ceremony.rp_id(), %kind_name, "passkey request");
        if !ENTITLED.load(Ordering::Relaxed) {
            let error = PasskeysError::NotAllowed(
                "this build is not signed with the browser passkey entitlement".into(),
            );
            return fail(&key, &error);
        }
        // The sheet opens over the window that holds the tab.
        let window = chrome::with_tab(tab, |chrome| chrome.window()).flatten();
        let (Some(mtm), Some(window)) = (MainThreadMarker::new(), window) else {
            return fail(&key, &PasskeysError::NotAllowed("no browser window".into()));
        };
        let finished = Rc::new(Cell::new(false));
        let done = {
            let (key, finished) = (key.clone(), finished.clone());
            Box::new(move |outcome: system::Outcome| {
                finished.set(true);
                RUNNING.with(|r| r.borrow_mut().remove(&key));
                passkeys::reply(
                    &key,
                    outcome
                        .map(|json| json.to_string())
                        .map_err(|e| e.to_json()),
                );
            })
        };
        let handle = system::run(mtm, ceremony, &window, done);
        // The system can answer at once, for example when the human denied access.
        if !finished.get() {
            RUNNING.with(|r| r.borrow_mut().insert(key, handle));
        }
    }

    fn cancel(&self, key: &PasskeyKey) {
        let handle = RUNNING.with(|r| r.borrow().get(key).copied());
        if let (Some(mtm), Some(handle)) = (MainThreadMarker::new(), handle) {
            system::cancel(mtm, handle);
        }
    }
}
