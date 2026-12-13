//! Asks macOS for Bluetooth when a human tab signs in with a phone or a security
//! key nearby.
//!
//! The engine raises [`PageEvent::NearbySignIn`] when a page starts a WebAuthn
//! request that may reach one. Chromium does not ask macOS for Bluetooth, so until
//! the human allows it the page waits on "Connecting". Here we read where Bluetooth
//! stands: not asked yet, we ask, and macOS shows its prompt. Off in System
//! Settings, we say so in a card over the page, once per site, with a button to the
//! Bluetooth pane. The card does not block the page or take keyboard focus.
//!
//! Only the focused page in front of the key window, driven by the human, asks. A
//! background tab, a page loading ahead or a tab an agent drives never does. Everything runs on the main thread.
//!
//! [`PageEvent::NearbySignIn`]: tandem_engine_cef::embed::PageEvent::NearbySignIn

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::MainThreadMarker;
use tandem_access::Access;
use tandem_core::TabId;
use tandem_engine_cef::embed::LiveBrowser;
use tandem_ui_mac::mac::{Choice, PromptSpec, TabPrompt, open_system_settings};
use tandem_ui_mac::model::nearby_sign_in::{self, Step};
use tandem_ui_mac::model::sign_in_gate::Refusal;
use tandem_ui_mac::model::site_notices::{self, Notices};

#[derive(Default)]
struct State {
    notices: Notices,
    /// Each tab's browser, to draw over its view.
    browsers: HashMap<TabId, LiveBrowser>,
    /// Each tab's page address, to name its site.
    urls: HashMap<TabId, String>,
    /// The card on screen in each tab.
    cards: HashMap<TabId, TabPrompt>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Records a tab's browser once it arrives.
pub(crate) fn set_browser(tab: TabId, browser: LiveBrowser) {
    STATE.with(|s| s.borrow_mut().browsers.insert(tab, browser));
}

/// The tab's page moved to `url`.
pub(crate) fn address_changed(tab: TabId, url: &str) {
    STATE.with(|s| s.borrow_mut().urls.insert(tab, url.to_owned()));
}

/// A new document loaded in the tab. A card for another site goes away.
pub(crate) fn load_started(tab: TabId, url: &str) {
    let card = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.urls.insert(tab, url.to_owned());
        let site = site_notices::site_of(url);
        if s.notices.page_loaded(tab, site.as_deref()) {
            s.cards.remove(&tab)
        } else {
            None
        }
    });
    if let Some(card) = card {
        card.dismiss();
    }
}

/// The tab closed or its page unloaded.
pub(crate) fn detach(tab: TabId) {
    let card = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.notices.forget(tab);
        s.browsers.remove(&tab);
        s.urls.remove(&tab);
        s.cards.remove(&tab)
    });
    if let Some(card) = card {
        card.dismiss();
    }
}

/// The tab's page started a sign-in that may reach a phone or a security key.
/// `refused` says why it may not ask, when the gate refused it. See `chrome::sign_in`.
pub(crate) fn started(tab: TabId, refused: Option<Refusal>) {
    if let Some(refusal) = refused {
        tracing::info!(%tab, why = refusal.name(), "nearby sign-in. not asking");
        return;
    }
    tandem_access::check(Access::Bluetooth, move |state| {
        let step = nearby_sign_in::step(state);
        tracing::info!(%tab, ?state, ?step, "nearby sign-in");
        match step {
            Step::Ask => tandem_access::ask(Access::Bluetooth, move |state| {
                tracing::info!(%tab, ?state, "bluetooth answered for a sign-in");
            }),
            Step::Tell => tell(tab),
            Step::Nothing => {}
        }
    });
}

/// Shows the card that Bluetooth is off, if it is due for this site.
fn tell(tab: TabId) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let due = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let site = s.urls.get(&tab).and_then(|u| site_notices::site_of(u))?;
        if !s.notices.due(tab, &site) {
            return None;
        }
        let view = s.browsers.get(&tab).and_then(LiveBrowser::view);
        if view.is_none() {
            s.notices.forget(tab);
        }
        view
    });
    let Some(view) = due else {
        return;
    };
    let copy = nearby_sign_in::notice();
    let spec = PromptSpec {
        site: None,
        code: None,
        agent: None,
        title: copy.title,
        message: copy.message,
        fields: Vec::new(),
        rows: Vec::new(),
        accept: copy.accept.to_owned(),
        decline: copy.decline.map(str::to_owned),
        also: None,
        modal: false,
        takes_focus: false,
    };
    let on_answer = Box::new(move |choice: Choice, _: Vec<String>| {
        let card = STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.notices.closed(tab);
            s.cards.remove(&tab)
        });
        drop(card);
        if choice.accepted() {
            open_system_settings(Access::Bluetooth);
        }
    });
    let card = TabPrompt::show(mtm, &view, &spec, on_answer);
    let old = STATE.with(|s| s.borrow_mut().cards.insert(tab, card));
    if let Some(old) = old {
        old.dismiss();
    }
}
