//! Tells you when a site's protected media will not play in tandem.
//!
//! The engine reports [`PageEvent::ProtectedMediaRefused`] each time a license is
//! refused. [`Notices`] decides whether to say so, and this module draws the prompt
//! card near the top of that tab's page. The card does not block the page or take
//! keyboard focus. "More information" swaps it for a second card that explains why.
//! See docs/media.md. Everything runs on the main thread.
//!
//! [`PageEvent::ProtectedMediaRefused`]: tandem_engine_cef::embed::PageEvent::ProtectedMediaRefused

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::MainThreadMarker;
use tandem_core::TabId;
use tandem_engine_cef::embed::LiveBrowser;
use tandem_ui_mac::mac::{Choice, PromptSpec, TabPrompt};
use tandem_ui_mac::model::protected_media;
use tandem_ui_mac::model::site_notices::{self, NoticeCopy, Notices};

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

/// A new document loaded in the tab. A notice for another site goes away.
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

/// The tab's page refused to play protected media. Shows the notice if it is due.
pub(crate) fn refused(tab: TabId) {
    let due = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let site = s.urls.get(&tab).and_then(|u| site_notices::site_of(u))?;
        let shows = s.notices.due(tab, &site);
        tracing::info!(%tab, shows, "protected media refused");
        shows.then_some(site)
    });
    if let Some(site) = due {
        // Once per notice shown, not per refusal: a player retries many times.
        tandem_telemetry::record(tandem_telemetry::Event::MissingFeature {
            feature: tandem_telemetry::Missing::Drm,
        });
        show(tab, &protected_media::notice(&site), true);
    }
}

/// Draws `copy` over the tab's page. `first` is the notice, whose accept button
/// opens the explanation. Any other answer closes it.
fn show(tab: TabId, copy: &NoticeCopy, first: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(view) = STATE.with(|s| s.borrow().browsers.get(&tab).and_then(LiveBrowser::view))
    else {
        tracing::debug!(%tab, "no page view for the protected media notice");
        STATE.with(|s| s.borrow_mut().notices.forget(tab));
        return;
    };
    let spec = PromptSpec {
        site: None,
        code: None,
        agent: None,
        title: copy.title.clone(),
        message: copy.message.clone(),
        fields: Vec::new(),
        rows: Vec::new(),
        accept: copy.accept.to_owned(),
        decline: copy.decline.map(str::to_owned),
        also: None,
        modal: false,
        takes_focus: false,
    };
    let on_answer = Box::new(move |choice: Choice, _: Vec<String>| {
        let accepted = choice.accepted();
        let card = STATE.with(|s| s.borrow_mut().cards.remove(&tab));
        drop(card);
        if first && accepted {
            show(tab, &protected_media::explanation(), false);
        } else {
            STATE.with(|s| s.borrow_mut().notices.closed(tab));
        }
    });
    let card = TabPrompt::show(mtm, &view, &spec, on_answer);
    let old = STATE.with(|s| s.borrow_mut().cards.insert(tab, card));
    if let Some(old) = old {
        old.dismiss();
    }
}
