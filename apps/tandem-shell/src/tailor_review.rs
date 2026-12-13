//! The tailor review card: shows a tailor waiting for review over the page it is for.
//!
//! Every tailor, the human's or an agent's, waits for this card before it runs. While
//! the card shows, the page shows the tailor's CSS, so the human sees what it does.
//! Its JS runs only once they approve. The card names who wrote the code and shows all
//! of it. It never takes keyboard focus, so a Return meant for the page never approves
//! anything. Words come from [`tandem_ui_mac::model::tailors`].
//! Everything runs on the main thread.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use objc2::MainThreadMarker;
use tandem_core::TabId;
use tandem_engine_cef::embed::LiveBrowser;
use tandem_tailors::{MadeBy, Tailor};
use tandem_telemetry::Event;
use tandem_ui_mac::mac::{Choice, PromptSpec, TabPrompt};
use tandem_ui_mac::model::tailors;

/// The card on screen in one tab, and what it shows.
struct Card {
    prompt: TabPrompt,
    /// The tailor's ID and the fingerprint of what waits, so a new change shows anew.
    key: (String, String),
}

#[derive(Default)]
struct State {
    browsers: HashMap<TabId, LiveBrowser>,
    cards: HashMap<TabId, Card>,
    /// What the human put off with "Not now", until it changes.
    later: HashSet<(String, String)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn key(tailor: &Tailor) -> Option<(String, String)> {
    let waiting = tailor.waiting.as_ref()?;
    Some((tailor.id.clone(), waiting.body.fingerprint()))
}

/// Records a tab's browser once it arrives.
pub(crate) fn set_browser(tab: TabId, browser: LiveBrowser) {
    STATE.with(|s| s.borrow_mut().browsers.insert(tab, browser));
}

/// `tab`'s browser, once it arrived.
pub(crate) fn browser(tab: TabId) -> Option<LiveBrowser> {
    STATE.with(|s| s.borrow().browsers.get(&tab).cloned())
}

/// The tab closed. Its card goes with it.
pub(crate) fn detach(tab: TabId) {
    let card = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.browsers.remove(&tab);
        s.cards.remove(&tab)
    });
    if let Some(card) = card {
        card.prompt.dismiss();
    }
}

/// A tab started a new page. Its card goes, and one for the new page may come.
pub(crate) fn load_started(tab: TabId) {
    let card = STATE.with(|s| s.borrow_mut().cards.remove(&tab));
    if let Some(card) = card {
        card.prompt.dismiss();
    }
    // The new document has no preview to clear. Wait for its URL to settle.
    tandem_engine_cef::embed::post_to_ui(move || check(tab));
}

/// Tailors changed. Every tab shows the card its page now needs.
pub(crate) fn tailors_changed() {
    let tabs: Vec<TabId> = STATE.with(|s| s.borrow().browsers.keys().copied().collect());
    for tab in tabs {
        check(tab);
    }
}

/// Shows the card for tailor `id` in `tab`, even one the human put off.
pub(crate) fn review(tab: TabId, id: &str) {
    STATE.with(|s| s.borrow_mut().later.retain(|(later, _)| later != id));
    check(tab);
}

pub(crate) fn tailors_on(url: &str) -> Vec<Tailor> {
    let Some(store) = crate::tailors::store() else {
        return Vec::new();
    };
    store.for_page(url).unwrap_or_else(|error| {
        tracing::warn!(%error, "could not read tailors");
        Vec::new()
    })
}

/// Shows, keeps or takes away `tab`'s card.
fn check(tab: TabId) {
    let Some(browser) = browser(tab) else {
        return;
    };
    let url = browser.url().unwrap_or_default();
    let on_page = tailors_on(&url);
    let later = STATE.with(|s| s.borrow().later.clone());
    let due = on_page
        .iter()
        .filter(|t| key(t).is_some_and(|k| !later.contains(&k)))
        .find(|t| tailors::waiting_on(std::slice::from_ref(t), &url).is_some());
    let shown = STATE.with(|s| s.borrow().cards.get(&tab).map(|c| c.key.clone()));
    let wanted = due.and_then(key);
    if shown == wanted {
        return;
    }
    let old = STATE.with(|s| s.borrow_mut().cards.remove(&tab));
    if let Some(old) = old {
        old.prompt.dismiss();
        browser.preview_tailor_css(None);
    }
    if let Some(tailor) = due {
        show(tab, &browser, tailor);
    }
}

fn show(tab: TabId, browser: &LiveBrowser, tailor: &Tailor) {
    let (Some(mtm), Some(view), Some(review), Some(key)) = (
        MainThreadMarker::new(),
        browser.view(),
        tailors::review(tailor),
        key(tailor),
    ) else {
        return;
    };
    let css = tailor.waiting.as_ref().map(|w| w.body.css.clone());
    browser.preview_tailor_css(css.as_deref());
    let spec = PromptSpec {
        site: None,
        agent: None,
        title: review.title,
        message: review.message,
        code: Some(review.code),
        fields: Vec::new(),
        rows: Vec::new(),
        accept: tailors::APPROVE.to_owned(),
        decline: Some(tailors::DISCARD.to_owned()),
        also: Some(tailors::NOT_NOW.to_owned()),
        modal: false,
        takes_focus: false,
    };
    let id = tailor.id.clone();
    let answered = key.clone();
    let on_answer = Box::new(move |choice: Choice, _: Vec<String>| {
        let card = STATE.with(|s| s.borrow_mut().cards.remove(&tab));
        drop(card);
        if let Some(browser) = self::browser(tab) {
            browser.preview_tailor_css(None);
        }
        answer(choice, &id, answered.clone());
    });
    let prompt = TabPrompt::show(mtm, &view, &spec, on_answer);
    STATE.with(|s| s.borrow_mut().cards.insert(tab, Card { prompt, key }));
}

fn answer(choice: Choice, id: &str, key: (String, String)) {
    let Some(store) = crate::tailors::store() else {
        return;
    };
    match choice {
        Choice::Accept => match store.approve(id) {
            Ok(tailor) => {
                tracing::info!(tailor = id, "tailor approved");
                let made_by = match tailor.made_by {
                    MadeBy::You => "you",
                    MadeBy::Agent { .. } => "agent",
                };
                let has_js = tailor.live.as_ref().is_some_and(|b| b.js.is_some());
                tandem_telemetry::record(Event::TailorSaved { made_by, has_js });
            }
            Err(error) => tracing::warn!(%error, "could not approve a tailor"),
        },
        Choice::Decline | Choice::Row(_) => {
            if let Err(error) = store.discard(id) {
                tracing::warn!(%error, "could not discard a tailor");
            }
        }
        Choice::Also => {
            STATE.with(|s| s.borrow_mut().later.insert(key));
        }
    }
}
