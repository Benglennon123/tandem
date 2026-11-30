//! The trail card: what an agent did in its tab, under the control pill.
//!
//! A `sheet` card with the one shadow, headed "Steps", then one line per step,
//! newest at the bottom. Steps are mono, the agent's voice. The latest is in
//! the accent while the agent works. Pages are in ink in the interface face.
//! The model is [`crate::model::trail`]. See ADR 0033.

use std::cell::{Cell, RefCell};

use tandem_core::trail::Step;

use super::*;
use crate::model::trail::{Line, LineKind, TrailView, card_height, rows_that_fit};
use crate::model::{Tone, agents::GroupState};
use crate::tokens::trail as tokens;

/// The trail card's views, and whether it is open.
pub(super) struct TrailViews {
    pub(super) host: Retained<EventView>,
    body: Retained<Surface>,
    header: Retained<NSTextField>,
    rows: RefCell<Vec<Retained<NSTextField>>>,
    /// Open or closed, and how far back the human scrolled.
    view: Cell<TrailView>,
    /// Lines and rows of room at the last sync, for scrolling.
    extent: Cell<(usize, usize)>,
}

impl State {
    /// The broker reports a step an agent took in `tab`.
    pub(crate) fn agent_step(&mut self, tab: TabId, step: Step) {
        if let Err(error) = self.browser.push_step(tab, step) {
            tracing::debug!(%tab, %error, "step for a tab that is not an agent's");
            return;
        }
        if self.browser.active_tab().is_some_and(|t| t.id == tab) {
            self.sync_trail(&self.chrome_now());
        }
    }

    /// The human pressed "Steps" on the pill: open or close the trail.
    pub(super) fn toggle_trail(&mut self) {
        let mut view = self.ui.trail.view.get();
        view.toggle();
        self.ui.trail.view.set(view);
        tracing::debug!(open = view.is_open(), "trail toggled");
        self.render(FADE_DURATION);
    }

    /// Scrolls the trail by `dy` points, to older steps when positive.
    pub(super) fn scroll_trail(&mut self, dy: f64) -> bool {
        let trail = &self.ui.trail;
        let (total, fits) = trail.extent.get();
        let mut view = trail.view.get();
        if view.scroll(dy, total, fits) {
            trail.view.set(view);
            self.sync_trail(&self.chrome_now());
        }
        true
    }

    /// True when "Steps" shows the trail is open.
    pub(super) fn trail_open(&self) -> bool {
        self.ui.trail.view.get().is_open()
    }

    /// Shows the active agent tab's trail under the pill, or hides the card.
    pub(super) fn sync_trail(&self, chrome: &ChromeLayout) {
        let trail = &self.ui.trail;
        let shown = self.browser.active_tab().and_then(|tab| {
            let agent = tab.agent.as_ref()?;
            // The replay card covers the page, so the trail gives way to it.
            let open = trail.view.get().is_open()
                && !self.ui.pill.host.isHidden()
                && !self.replay_showing();
            (open && !agent.trail.is_empty()).then_some((tab.id, agent))
        });
        let Some((tab, agent)) = shown else {
            fade_out(&trail.host);
            return;
        };
        let mut view = trail.view.get();
        view.show_tab(tab);
        trail.view.set(view);

        let live = self.appearance.tone(GroupState::of([&agent.control])) == Tone::Live;
        let lines = agent.trail.lines(&agent.name, live);
        let pill = self.ui.pill.host.frame();
        let c = chrome.content;
        let top = pill.origin.y + pill.size.height + space::S8;
        let fits = rows_that_fit(c.max_y() - top - space::S12);
        trail.extent.set((lines.len(), fits));
        let range = view.range(lines.len(), fits);
        let width = tokens::WIDTH.min(c.width - space::S48).max(0.0);
        let height = card_height(range.len());
        let x = (pill.origin.x + pill.size.width / 2.0 - width / 2.0).round();
        trail
            .host
            .setFrame(ns_rect(Rect::new(x, top, width, height)));
        trail
            .body
            .setFrame(ns_rect(Rect::new(0.0, 0.0, width, height)));
        place_label(
            &trail.header,
            space::S16,
            width - space::S32,
            tokens::HEADER,
        );
        self.place_rows(&lines[range], width);
        fade_in(&trail.host);
    }

    /// Fills the card's rows with `lines`, making rows as needed and hiding spares.
    fn place_rows(&self, lines: &[Line], width: f64) {
        let trail = &self.ui.trail;
        let mut rows = trail.rows.borrow_mut();
        while rows.len() < lines.len() {
            let row = label(self.mtm, "", text::SMALL, Face::Mono, Color::Ink2);
            trail.body.addSubview(&row);
            rows.push(row);
        }
        for (i, row) in rows.iter().enumerate() {
            let Some(line) = lines.get(i) else {
                row.setHidden(true);
                continue;
            };
            let (face, tint) = look(line.kind);
            row.setFont(Some(&font(self.mtm, text::SMALL, face)));
            row.setTextColor(Some(&color(tint)));
            set_text(row, &line.text);
            row.setToolTip(Some(&NSString::from_str(&line.text)));
            // A handful of rows, so the cast is exact.
            #[allow(clippy::cast_precision_loss)]
            let y = tokens::HEADER + i as f64 * tokens::ROW;
            let h = row.intrinsicContentSize().height.ceil();
            row.setFrame(ns_rect(Rect::new(
                space::S16,
                y + ((tokens::ROW - h) / 2.0).round(),
                (width - space::S32).max(0.0),
                h,
            )));
            row.setHidden(false);
        }
    }
}

/// The face and color a line shows in.
fn look(kind: LineKind) -> (Face, Color) {
    match kind {
        LineKind::Earlier => (Face::Ui, Color::Ink3),
        LineKind::Page => (Face::Ui, Color::Ink),
        LineKind::Step => (Face::Mono, Color::Ink2),
        LineKind::Latest => (Face::Mono, Color::Accent),
        LineKind::Control => (Face::Ui, Color::Ink2),
    }
}

/// Fades a hidden card in over `fast`.
fn fade_in(host: &EventView) {
    if host.isHidden() || host.alphaValue() < 1.0 {
        if host.isHidden() {
            host.setAlphaValue(0.0);
            host.setHidden(false);
        }
        animate(FADE_DURATION, || host.setAlphaValue(1.0));
    }
}

/// Fades a shown card out over `fast`, then hides it unless it came back.
fn fade_out(host: &Retained<EventView>) {
    if host.isHidden() {
        return;
    }
    let after = host.clone();
    animate_then(
        FADE_DURATION,
        Ease::In,
        || host.setAlphaValue(0.0),
        move || {
            if after.alphaValue() <= 0.0 {
                after.setHidden(true);
            }
        },
    );
}

/// The trail card, hidden until an agent tab with steps shows.
pub(super) fn build_trail(
    mtm: MainThreadMarker,
    controller: &ChromeController,
    root: &NSView,
) -> TrailViews {
    // Takes clicks and scrolls, so they never reach the page under it.
    let host = EventView::new(mtm, Source::Trail, true, false);
    host.set_handler(handler(controller));
    host.setHidden(true);
    let body = Surface::new(mtm, Fill::Sheet, radius::SHEET);
    body.set_shadow(true);
    host.addSubview(&body);
    let header = label(mtm, "Steps", text::CAPTION, Face::Ui, Color::Ink3);
    body.addSubview(&header);
    root.addSubview(&host);
    TrailViews {
        host,
        body,
        header,
        rows: RefCell::new(Vec::new()),
        view: Cell::new(TrailView::default()),
        extent: Cell::new((0, 0)),
    }
}
