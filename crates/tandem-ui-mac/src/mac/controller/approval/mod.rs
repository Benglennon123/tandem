//! Approvals: an agent asks before it does what cannot be undone. See ADR 0037
//! and ADR 0059.
//!
//! While the agent panel is open, the ask sits in its steps, under the line that
//! says what the agent wants to do (`ask`). While the panel is folded or not
//! showing, a card over the page asks instead (`card`), so the human is never
//! stuck. Both answer through [`State::answer_approval`], which closes the ask in
//! the model and passes the answer to the app. The words are
//! [`crate::model::approval`].

mod ask;
mod card;

use tandem_core::Ask;

use self::ask::AskViews;
use self::card::Fallback;
use super::*;
use crate::model::approval::Choice;
use crate::model::layout::Dock;

/// The ask in the panel and the card over the page.
pub(super) struct ApprovalViews {
    /// The reason and buttons in the panel's steps.
    pub(super) ask: AskViews,
    /// The card over the page, while the panel cannot ask.
    card: Fallback,
}

impl State {
    /// The ask the open panel shows: the active tab's, while its panel is open.
    pub(super) fn panel_ask(&self) -> Option<(TabId, &Ask)> {
        self.ui
            .pill
            .docked
            .get()
            .filter(|(_, dock)| *dock == Dock::Open)?;
        let tab = self.browser.active_tab()?;
        Some((tab.id, tab.agent.as_ref()?.open_ask()?))
    }

    /// The human answered `tab`'s ask with `choice`, in the panel or on the card.
    pub(super) fn answer_approval(&mut self, tab: TabId, choice: Choice) {
        let ask = self
            .browser
            .tab(tab)
            .and_then(|t| t.agent.as_ref()?.open_ask().cloned());
        let Some(ask) = ask else {
            return;
        };
        let answer = choice.answer(&ask);
        if self.browser.answer_approval(tab, answer) {
            tracing::info!(%tab, ?answer, "human answered an approval");
            self.content.answer_approval(tab, answer);
            self.render(FADE_DURATION);
        }
    }

    /// Shows the card over the page when the active tab asks and its panel cannot.
    pub(super) fn sync_approval(&self) {
        let wanted = if self.cover_open() || self.panel_ask().is_some() {
            None
        } else {
            self.browser
                .active_tab()
                .and_then(|t| Some((t.id, t.agent.as_ref()?)))
                .and_then(|(id, agent)| Some((id, agent.open_ask()?, agent.name.as_str())))
        };
        let page = self.ui.mounted.as_ref().map(|(tab, view)| (*tab, view));
        self.ui.approval.card.sync(self.mtm, wanted, page);
    }
}

/// The ask's views and the card's slot. The ask's views sit in the trail's host,
/// so they take its clicks and never keyboard focus.
pub(super) fn build_approval(
    mtm: MainThreadMarker,
    controller: &ChromeController,
    trail: &NSView,
) -> ApprovalViews {
    ApprovalViews {
        ask: AskViews::new(mtm, trail),
        card: Fallback::new(controller),
    }
}
