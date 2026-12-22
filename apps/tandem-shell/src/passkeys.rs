//! Which pages may use passkeys, and the bridge to the macOS system manager.
//!
//! Chromium runs passkeys itself, and asks [`may_start`] before each request that would
//! show something. The rest of this module is the bridge, a second way that is off
//! until Apple grants its entitlement. It hides the passkeys Chromium saved on this
//! Mac, see the passkey flow in `docs/architecture/pages.md`.
//!
//! With the bridge on, the engine forwards each page's WebAuthn request here. We refuse it unless the page
//! is the focused one in front of the key window and the human drives it (see
//! `chrome::sign_in`), check it with `tandem-passkeys`, and run it in the system
//! passkey sheet over that window. Keys never leave iCloud Keychain.
//!
//! The bridge is on only when the app is signed with Apple's browser passkey
//! entitlement. `TANDEM_PASSKEYS=1` turns the bridge on anyway, for development.
//! Requests then reach this module but fail with `NotAllowedError` before the system
//! is asked, since an unentitled call never completes. Runs on the main thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use objc2::MainThreadMarker;
use tandem_core::TabId;
use tandem_engine_cef::passkey_gate::{self, Asking};
use tandem_engine_cef::passkeys::{self, PasskeyHost, PasskeyKey, PasskeyRequest};
use tandem_passkeys::system::{self, Handle};
use tandem_passkeys::{Ceremony, Kind, PasskeysError};
use tandem_ui_mac::model::sign_in_gate::Refusal;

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
    // Chromium's own passkeys ask here too, bridge or not.
    passkey_gate::install(Box::new(may_start));
    let entitled = system::entitled();
    ENTITLED.store(entitled, Ordering::Relaxed);
    let forced = tandem_core::flags::PASSKEYS.is_on();
    if !entitled && !forced {
        tracing::info!(
            entitlement = system::ENTITLEMENT,
            "passkey bridge off. the app is not signed with the browser passkey entitlement"
        );
        return;
    }
    tracing::info!(entitled, "passkey bridge on");
    passkeys::install(Rc::new(Host));
}

/// Whether a page may start one of Chromium's own passkey requests: only the focused
/// page in front, or a sign-in popup, that the human drives.
fn may_start(asking: &Asking) -> bool {
    let decided = match asking.popup {
        Some(popup) => chrome::sign_in::check_popup(popup),
        None => {
            tab_of(asking.browser).map_or(Err(Refusal::NotFront), chrome::sign_in::check_chromium)
        }
    };
    if let Err(refusal) = decided {
        tracing::info!(
            browser = asking.browser,
            why = refusal.name(),
            "passkey refused"
        );
    }
    decided.is_ok()
}

/// Remembers which tab a browser belongs to.
pub(crate) fn track(browser: i32, tab: TabId) {
    TABS.with(|t| t.borrow_mut().insert(browser, tab));
}

/// The tab `browser` shows, if it is still open.
pub(crate) fn tab_of(browser: i32) -> Option<TabId> {
    TABS.with(|t| t.borrow().get(&browser).copied())
}

/// Forgets a closed tab's browser.
pub(crate) fn untrack(tab: TabId) {
    TABS.with(|t| t.borrow_mut().retain(|_, v| *v != tab));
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
        // Only the focused page in front of the key window, driven by the human,
        // may raise the system sheet. Anything else would pop it over their work.
        let tab = TABS.with(|t| t.borrow().get(&key.browser()).copied());
        let window = match tab.map(|tab| chrome::sign_in::check(tab, &frame_url, &top_url)) {
            Some(Ok(window)) => window,
            refused => {
                let refusal = match refused {
                    Some(Err(refusal)) => refusal,
                    _ => Refusal::NotFront,
                };
                tracing::info!(
                    browser = key.browser(),
                    why = refusal.name(),
                    "passkey refused"
                );
                return fail(&key, &PasskeysError::NotAllowed(refusal.message().into()));
            }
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
        // The sheet opens over the window that shows the page.
        let Some(mtm) = MainThreadMarker::new() else {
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
