//! Offers to save the login the human just used, in a card over the tab's page.
//!
//! Chromium's password manager finds the login and decides when to offer. The
//! engine reports [`PageEvent::PasswordSaveOffered`], this module draws the prompt
//! card near the top of the tab's page, and the answer goes back to Chromium. The
//! card never shows a password, does not block the page and does not take focus.
//! Chromium offers once the sign-in's next page loads, so a load leaves the card
//! alone. A newer offer replaces it. Main thread only.
//!
//! [`PageEvent::PasswordSaveOffered`]: tandem_engine_cef::embed::PageEvent::PasswordSaveOffered

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::MainThreadMarker;
use tandem_core::TabId;
use tandem_engine_cef::embed::LiveBrowser;
use tandem_engine_cef::passwords::{SaveAnswer, SaveOffer};
use tandem_ui_mac::mac::{Choice, PromptSite, PromptSpec, TabPrompt};
use tandem_ui_mac::model::password_save;

#[derive(Default)]
struct State {
    /// Each tab's browser, to draw over its view and answer through.
    browsers: HashMap<TabId, LiveBrowser>,
    /// The card on screen in each tab, and the offer it answers.
    cards: HashMap<TabId, (TabPrompt, i32)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Records a tab's browser once it arrives. It may replace one that stopped
/// responding, whose offer went with it, so a card left from it goes too.
pub(crate) fn set_browser(tab: TabId, browser: LiveBrowser) {
    withdraw(tab);
    STATE.with(|s| s.borrow_mut().browsers.insert(tab, browser));
}

/// The tab closed or its page unloaded.
pub(crate) fn detach(tab: TabId) {
    let card = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.browsers.remove(&tab);
        s.cards.remove(&tab)
    });
    if let Some((card, _)) = card {
        card.dismiss();
    }
}

/// An agent took the tab. The offer was made to the human and Chromium dropped it
/// with the take, so its card goes too.
pub(crate) fn withdraw(tab: TabId) {
    let card = STATE.with(|s| s.borrow_mut().cards.remove(&tab));
    if let Some((card, _)) = card {
        card.dismiss();
    }
}

/// The password manager offers to save or update a login. Shows the card, in place
/// of any older one in the tab.
pub(crate) fn offered(tab: TabId, offer: SaveOffer) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(view) = STATE.with(|s| s.borrow().browsers.get(&tab).and_then(LiveBrowser::view))
    else {
        tracing::debug!(%tab, "no page view for the password card");
        return;
    };
    let copy = password_save::copy(&offer.origin, &offer.username, offer.update);
    let spec = PromptSpec {
        code: None,
        agent: None,
        title: copy.title.to_owned(),
        message: copy.message,
        site: Some(PromptSite {
            icon: crate::chrome::site_icon(&offer.origin),
            letter: copy.letter,
        }),
        fields: Vec::new(),
        rows: Vec::new(),
        accept: copy.accept.to_owned(),
        decline: Some(copy.decline.to_owned()),
        also: copy.never.map(str::to_owned),
        modal: false,
        takes_focus: false,
    };
    let id = offer.offer;
    let on_answer = Box::new(move |choice: Choice, _: Vec<String>| {
        let answer = match choice {
            Choice::Accept => SaveAnswer::Save,
            Choice::Also => SaveAnswer::Never,
            Choice::Decline | Choice::Row(_) => SaveAnswer::NotNow,
        };
        let browser = STATE.with(|s| {
            let mut s = s.borrow_mut();
            if s.cards.get(&tab).is_some_and(|(_, shown)| *shown == id) {
                s.cards.remove(&tab);
            }
            s.browsers.get(&tab).cloned()
        });
        if let Some(browser) = browser {
            tandem_engine_cef::passwords::answer(&browser, id, answer);
        }
        tracing::info!(%tab, ?answer, "password card answered");
    });
    let card = TabPrompt::show(mtm, &view, &spec, on_answer);
    let old = STATE.with(|s| s.borrow_mut().cards.insert(tab, (card, id)));
    if let Some((old, _)) = old {
        old.dismiss();
    }
}

/// Waits for `call` on this thread, which may never be the main one. `None` if it has no
/// way to wait.
pub(crate) fn wait<T>(call: impl Future<Output = T>) -> Option<T> {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .inspect_err(|error| tracing::warn!(%error, "no runtime for a password call"))
        .ok()
        .map(|runtime| runtime.block_on(call))
}

/// Adds passwords another browser saved to tandem's password store, and returns how
/// many it took and how many it already had. Blocks, so it runs on the import's own
/// thread, never the main one.
pub(crate) fn import(passwords: Vec<tandem_import::SavedPassword>) -> Option<(usize, usize)> {
    let logins: Vec<_> = passwords
        .into_iter()
        .map(|p| tandem_engine_cef::passwords::ImportedLogin {
            url: p.url,
            username: p.username,
            password: p.password,
        })
        .collect();
    match wait(tandem_engine_cef::passwords::add_logins(logins))? {
        Ok(done) => {
            tracing::info!(
                added = done.added,
                skipped = done.skipped,
                "passwords imported"
            );
            Some((done.added, done.skipped))
        }
        Err(error) => {
            tracing::warn!(%error, "passwords not imported");
            None
        }
    }
}
