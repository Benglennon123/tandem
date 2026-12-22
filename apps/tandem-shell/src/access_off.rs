//! Tells the human when macOS keeps something a page needs from tandem: Bluetooth
//! for a sign-in nearby, the camera, the microphone or location.
//!
//! [`tell`] draws a card over the tab's page with a button to the right pane of
//! System Settings. The card does not block the page or take keyboard focus. When to
//! show it and what it says is [`access_off`]. Everything runs on the main thread.

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::MainThreadMarker;
use tandem_access::Access;
use tandem_core::TabId;
use tandem_engine_cef::embed::LiveBrowser;
use tandem_ui_mac::mac::{Choice, PromptSpec, TabPrompt, open_system_settings};
use tandem_ui_mac::model::access_off::{self, AccessNotices};
use tandem_ui_mac::model::site_notices;

#[derive(Default)]
struct State {
    notices: AccessNotices,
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

/// Shows the card that `off` is kept from tandem, if it is due for this site.
pub(crate) fn tell(tab: TabId, off: &[Access]) {
    let Some(&first) = off.first() else {
        return;
    };
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let due = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let site = s.urls.get(&tab).and_then(|u| site_notices::site_of(u))?;
        if !s.notices.due(tab, &site, off) {
            return None;
        }
        let view = s.browsers.get(&tab).and_then(LiveBrowser::view);
        if view.is_none() {
            s.notices.forget(tab);
        }
        view.map(|view| (view, site))
    });
    let Some((view, site)) = due else {
        return;
    };
    let copy = access_off::notice(off, &site);
    let spec = PromptSpec {
        site: None,
        code: None,
        agent: None,
        title: copy.title,
        message: copy.message,
        fields: Vec::new(),
        accept: copy.accept.to_owned(),
        decline: copy.decline.map(str::to_owned),
        also: None,
        modal: false,
        takes_focus: false,
    };
    let on_answer = Box::new(move |choice: Choice, _: Vec<String>| {
        let card = STATE.with(|s| {
            let mut s = s.borrow_mut();
            if choice.accepted() {
                s.notices.forget(tab);
            } else {
                s.notices.dismissed(tab);
            }
            s.cards.remove(&tab)
        });
        drop(card);
        if choice.accepted() {
            open_system_settings(first);
        }
    });
    let card = TabPrompt::show(mtm, &view, &spec, on_answer);
    let old = STATE.with(|s| s.borrow_mut().cards.insert(tab, card));
    if let Some(old) = old {
        old.dismiss();
    }
}
