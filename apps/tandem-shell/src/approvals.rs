//! The approval card: asks the human before an agent does what cannot be undone.
//!
//! The broker moves a tab to `AwaitingApproval` and reports it like any change of
//! control. This module draws a card over that tab's page with the words from
//! [`tandem_ui_mac::model::approval`], and passes the human's answer back to the
//! broker. The card leaves the page usable, so the human can read it first, and
//! never takes keyboard focus, so a Return meant for the page never allows anything.
//! See ADR 0037. Everything runs on the main thread.

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::MainThreadMarker;
use tandem_core::{Ask, Control, TabId};
use tandem_engine_cef::embed::LiveBrowser;
use tandem_ui_mac::mac::{Choice, PromptSpec, TabPrompt};
use tandem_ui_mac::model::approval;

use crate::control::ControlReporter;

#[derive(Default)]
struct State {
    /// Passes answers to the broker.
    reporter: Option<ControlReporter>,
    /// Each tab's browser, to draw over its view.
    browsers: HashMap<TabId, LiveBrowser>,
    /// The card on screen in each tab.
    cards: HashMap<TabId, TabPrompt>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Connects answers to the broker. Call once, before any tab opens.
pub(crate) fn install(reporter: ControlReporter) {
    STATE.with(|s| s.borrow_mut().reporter = Some(reporter));
}

/// Records a tab's browser once it arrives.
pub(crate) fn set_browser(tab: TabId, browser: LiveBrowser) {
    STATE.with(|s| s.borrow_mut().browsers.insert(tab, browser));
}

/// The tab closed. Its card goes with it.
pub(crate) fn detach(tab: TabId) {
    let card = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.browsers.remove(&tab);
        s.cards.remove(&tab)
    });
    if let Some(card) = card {
        card.dismiss();
    }
}

/// The broker changed who controls `tab`. Shows the card while it waits for approval,
/// and takes it away otherwise.
pub(crate) fn control_changed(tab: TabId, control: &Control) {
    let old = STATE.with(|s| s.borrow_mut().cards.remove(&tab));
    if let Some(old) = old {
        old.dismiss();
    }
    if let Control::AwaitingApproval { ask } = control {
        show(tab, ask);
    }
}

/// Draws the card for `ask` over the tab's page.
fn show(tab: TabId, ask: &Ask) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let found = STATE.with(|s| {
        let s = s.borrow();
        let view = s.browsers.get(&tab).and_then(LiveBrowser::view)?;
        Some((view, s.reporter.clone()?))
    });
    let Some((view, reporter)) = found else {
        // The panel still says it waits, and taking over answers it.
        tracing::warn!(%tab, "no page view for the approval card");
        return;
    };
    let copy = approval::copy(ask);
    let spec = PromptSpec {
        code: None,
        agent: reporter.agent_name(tab),
        title: copy.title,
        message: copy.message,
        fields: Vec::new(),
        accept: copy.accept.to_owned(),
        decline: Some(copy.decline.to_owned()),
        also: copy.also.map(str::to_owned),
        modal: false,
        takes_focus: false,
    };
    let ask = ask.clone();
    let on_answer = Box::new(move |choice: Choice, _: Vec<String>| {
        let card = STATE.with(|s| s.borrow_mut().cards.remove(&tab));
        drop(card);
        let answer = approval::answer(&ask, choice == Choice::Accept, choice == Choice::Also);
        reporter.answer(tab, answer);
    });
    let card = TabPrompt::show(mtm, &view, &spec, on_answer);
    STATE.with(|s| s.borrow_mut().cards.insert(tab, card));
}
