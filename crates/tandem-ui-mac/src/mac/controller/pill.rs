//! The control pill over an agent's page.

use super::*;

/// Height of the control pill over an agent's page.
pub(super) const PILL_HEIGHT: f64 = space::S32;

/// The pill over the page of a tab an agent owns: who drives it and the
/// one action the human can take.
pub(super) struct PillViews {
    pub(super) host: Retained<EventView>,
    pub(super) body: Retained<Surface>,
    pub(super) dot: Retained<Surface>,
    pub(super) message: Retained<NSTextField>,
    pub(super) action: Retained<NSTextField>,
}

impl State {
    /// The human pressed the control pill: take over from a working agent, or
    /// hand the tab back to the agent.
    pub(super) fn pill_click(&mut self) {
        let Some((tab, control)) = self
            .browser
            .active_tab()
            .and_then(|t| t.agent.as_ref().map(|a| (t.id, a.control.clone())))
        else {
            return;
        };
        let next = match control {
            Control::Agent => Control::Human,
            Control::AwaitingHuman { .. } | Control::Human => Control::Agent,
        };
        tracing::info!(%tab, ?next, "human changed agent control");
        if self.browser.set_control(tab, next.clone()).is_ok() {
            self.content.control_changed(tab, &next);
            self.render(FADE_DURATION);
        }
    }

    /// Shows the control pill and page outline while the active tab belongs to an agent.
    pub(super) fn sync_pill(&self, chrome: &ChromeLayout) {
        let pill = &self.ui.pill;
        let agent = self.browser.active_tab().and_then(|t| t.agent.as_ref());
        let Some(agent) = agent else {
            pill.host.setHidden(true);
            self.ui.card.set_outline(None);
            breathe(&pill.dot, false);
            return;
        };
        // The state's color: the accent while the agent works, needs-you while it waits.
        let (message, action, tone) = match &agent.control {
            Control::Agent => (
                format!("{} is working in this tab", agent.name),
                "Take over",
                Some(Color::Accent),
            ),
            Control::AwaitingHuman { reason } if reason.trim().is_empty() => (
                format!("{} needs you", agent.name),
                "Hand back",
                Some(Color::NeedsYou),
            ),
            Control::AwaitingHuman { reason } => (
                format!("{} needs you: {reason}", agent.name),
                "Hand back",
                Some(Color::NeedsYou),
            ),
            Control::Human => ("You have control".to_owned(), "Hand back", None),
        };
        set_text(&pill.message, &message);
        set_text(&pill.action, action);
        self.ui.card.set_outline(tone.map(|color| Outline {
            color,
            width: SHEET_OUTLINE,
        }));
        pill.body.set_outline(tone.map(|color| Outline {
            color,
            width: HAIRLINE,
        }));
        if let Some(tone) = tone {
            pill.dot.set_fill(Fill::Status(tone));
        }
        pill.dot.setHidden(tone.is_none());
        breathe(&pill.dot, matches!(agent.control, Control::Agent));

        let pad = space::S12;
        let gap = space::S12;
        let dot_w = if tone.is_some() {
            STATUS_DOT + space::S8
        } else {
            0.0
        };
        let msg_w = text_width(&pill.message);
        let act_w = text_width(&pill.action);
        let max_w = (chrome.content.width - space::S48).max(160.0);
        let width = (pad + dot_w + msg_w + gap + act_w + pad).min(max_w);
        let c = chrome.content;
        let frame = Rect::new(
            (c.x + (c.width - width) / 2.0).round(),
            c.y + space::S12,
            width,
            PILL_HEIGHT,
        );
        pill.host.setFrame(ns_rect(frame));
        pill.body
            .setFrame(ns_rect(Rect::new(0.0, 0.0, width, PILL_HEIGHT)));
        pill.dot.setFrame(ns_rect(Rect::new(
            pad,
            (PILL_HEIGHT - STATUS_DOT) / 2.0,
            STATUS_DOT,
            STATUS_DOT,
        )));
        let act_x = width - pad - act_w;
        place_label(
            &pill.message,
            pad + dot_w,
            act_x - gap - pad - dot_w,
            PILL_HEIGHT,
        );
        place_label(&pill.action, act_x, act_w, PILL_HEIGHT);
        pill.host.setHidden(false);
    }
}

/// The control pill over an agent's page. Hidden until an agent's tab shows.
pub(super) fn build_pill(
    mtm: MainThreadMarker,
    controller: &ChromeController,
    root: &NSView,
) -> PillViews {
    let host = EventView::new(mtm, Source::Pill, true, false);
    host.set_handler(handler(controller));
    host.setHidden(true);
    // A floating sheet. The accent shows only in its dot and outline; the
    // message is a status line, so it is mono; the action is yours, so it is ink.
    let body = Surface::new(mtm, Fill::Sheet, radius::CONTROL);
    body.set_shadow(true);
    host.addSubview(&body);
    let dot = Surface::new(mtm, Fill::Status(Color::Accent), STATUS_DOT / 2.0);
    body.addSubview(&dot);
    let message = label(mtm, "", text::SMALL, Face::Mono, Color::Ink);
    body.addSubview(&message);
    let action_style = TypeStyle {
        weight: Weight::Medium,
        ..text::SMALL
    };
    let action = label(mtm, "", action_style, Face::Ui, Color::Ink);
    body.addSubview(&action);
    root.addSubview(&host);
    PillViews {
        host,
        body,
        dot,
        message,
        action,
    }
}
