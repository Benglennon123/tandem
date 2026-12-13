//! The card over the page that asks while the agent panel cannot: folded to its
//! rail, or not showing. It sits over the active tab's page only, and goes when
//! the tab changes or the panel opens. It never takes keyboard focus.

use std::cell::RefCell;

use tandem_core::Ask;

use super::*;
use crate::mac::{Choice as CardChoice, PromptSpec, TabPrompt};
use crate::model::agent_mark::title_for;
use crate::model::approval;

/// The card on screen, if any, and the way back to the chrome for its answer.
pub(super) struct Fallback {
    shown: RefCell<Option<(TabId, Ask, TabPrompt)>>,
    controller: Weak<ChromeController>,
}

impl Fallback {
    /// No card yet.
    pub(super) fn new(controller: &ChromeController) -> Self {
        Self {
            shown: RefCell::new(None),
            controller: Weak::from(controller),
        }
    }

    /// Shows the card for `wanted`, a tab, its ask and its agent's name, over
    /// `page`, the tab whose page is on screen, or takes it away.
    pub(super) fn sync(
        &self,
        mtm: MainThreadMarker,
        wanted: Option<(TabId, &Ask, &str)>,
        page: Option<(TabId, &Retained<NSView>)>,
    ) {
        let mut shown = self.shown.borrow_mut();
        let same = match (&*shown, wanted) {
            (Some((tab, ask, _)), Some((want, wanted_ask, _))) => *tab == want && ask == wanted_ask,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        if let Some((_, _, card)) = shown.take() {
            card.dismiss();
        }
        let Some((tab, ask, agent)) = wanted else {
            return;
        };
        let Some((_, view)) = page.filter(|(on, _)| *on == tab) else {
            return;
        };
        let copy = approval::copy(ask);
        let spec = PromptSpec {
            site: None,
            code: None,
            agent: Some(title_for(agent)),
            title: copy.title,
            message: copy.message,
            fields: Vec::new(),
            rows: Vec::new(),
            accept: copy.accept.to_owned(),
            decline: Some(copy.decline.to_owned()),
            also: copy.also.map(str::to_owned),
            modal: false,
            takes_focus: false,
        };
        let controller = self.controller.clone();
        let on_answer = Box::new(move |choice: CardChoice, _: Vec<String>| {
            let Some(controller) = controller.load() else {
                return;
            };
            let choice = match choice {
                CardChoice::Accept => Choice::Accept,
                CardChoice::Also => Choice::Also,
                // An approval card has no rows.
                CardChoice::Decline | CardChoice::Row(_) => Choice::Decline,
            };
            controller.with_state(|s| s.answer_approval(tab, choice));
            controller.flush_requests();
        });
        let card = TabPrompt::show(mtm, view, &spec, on_answer);
        *shown = Some((tab, ask.clone(), card));
    }
}
