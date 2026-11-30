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
    /// "Steps", which opens and closes the trail.
    pub(super) steps: Retained<NSTextField>,
    /// "Replay", which plays the agent's steps as a video. Shown once there are frames.
    pub(super) replay: Retained<NSTextField>,
    pub(super) action: Retained<NSTextField>,
    /// Where "Steps" sits across the pill, from its left edge.
    steps_span: std::cell::Cell<(f64, f64)>,
    /// Where "Replay" sits, or nowhere while it is hidden.
    replay_span: std::cell::Cell<(f64, f64)>,
}

impl State {
    /// The human pressed the control pill at `x`: "Steps" opens or closes the
    /// trail, "Replay" plays the steps. Anywhere else takes over from a working
    /// agent, or hands back.
    pub(super) fn pill_press(&mut self, x: f64) {
        let (from, to) = self.ui.pill.steps_span.get();
        let (r_from, r_to) = self.ui.pill.replay_span.get();
        if (from..to).contains(&x) {
            self.toggle_trail();
        } else if (r_from..r_to).contains(&x) {
            self.open_replay();
        } else {
            self.pill_click();
        }
    }

    /// Takes over from a working agent, or hands the tab back to the agent.
    fn pill_click(&mut self) {
        // A done tab has no one to hand back to, so the pill does nothing.
        let Some((tab, next)) = self
            .browser
            .active_tab()
            .and_then(|t| Some((t.id, t.agent.as_ref()?.pill_next()?)))
        else {
            return;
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
            // The agent left. Nothing to hand back, so no action.
            _ if agent.done => (format!("{} is done", agent.name), "", None),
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
        // Your control, so ink: brighter while the trail shows.
        let steps_tint = if self.trail_open() {
            Color::Ink
        } else {
            Color::Ink2
        };
        pill.steps.setTextColor(Some(&color(steps_tint)));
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
        let steps_w = text_width(&pill.steps);
        let can_replay = self.can_replay();
        // "Replay" and the gap after it, once there is something to play.
        let replay_w = if can_replay {
            text_width(&pill.replay)
        } else {
            0.0
        };
        let replay_room = if can_replay { gap + replay_w } else { 0.0 };
        // A done tab's pill has no action, and no gap for one.
        let act_w = if action.is_empty() {
            0.0
        } else {
            text_width(&pill.action)
        };
        let act_room = if action.is_empty() { 0.0 } else { gap + act_w };
        let max_w = (chrome.content.width - space::S48).max(160.0);
        let width = (pad + dot_w + msg_w + gap + steps_w + replay_room + act_room + pad).min(max_w);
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
        let replay_x = width - pad - act_room - replay_w;
        let steps_x = width - pad - act_room - replay_room - steps_w;
        place_label(
            &pill.message,
            pad + dot_w,
            steps_x - gap - pad - dot_w,
            PILL_HEIGHT,
        );
        place_label(&pill.steps, steps_x, steps_w, PILL_HEIGHT);
        place_label(&pill.replay, replay_x, replay_w, PILL_HEIGHT);
        pill.replay.setHidden(!can_replay);
        place_label(&pill.action, act_x, act_w, PILL_HEIGHT);
        pill.action.setHidden(action.is_empty());
        // The gap either side of "Steps" is its target too.
        let half = gap / 2.0;
        pill.steps_span
            .set((steps_x - half, steps_x + steps_w + half));
        pill.replay_span.set(if can_replay {
            (replay_x - half, replay_x + replay_w + half)
        } else {
            (0.0, 0.0)
        });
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
    let steps = label(mtm, "Steps", text::SMALL, Face::Ui, Color::Ink2);
    body.addSubview(&steps);
    let replay = label(mtm, "Replay", text::SMALL, Face::Ui, Color::Ink2);
    replay.setHidden(true);
    body.addSubview(&replay);
    let action = label(mtm, "", action_style, Face::Ui, Color::Ink);
    body.addSubview(&action);
    root.addSubview(&host);
    PillViews {
        host,
        body,
        dot,
        message,
        steps,
        replay,
        action,
        steps_span: std::cell::Cell::new((0.0, 0.0)),
        replay_span: std::cell::Cell::new((0.0, 0.0)),
    }
}
