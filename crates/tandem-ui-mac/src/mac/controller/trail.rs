//! The trail: what an agent did in its tab, step by step, in the agent panel.
//!
//! One line per step on a timeline, newest at the bottom. A hairline runs down
//! the markers. Pages head the steps taken on them, in ink with a square marker.
//! The latest step is in ink with the accent dot, which breathes while the agent
//! works. The model is [`crate::model::trail`]. See ADR 0033.

use std::cell::{Cell, RefCell};

use tandem_core::trail::Step;

use super::*;
use crate::model::layout::Dock;
use crate::model::trail::{Line, LineKind, TrailView, rows_that_fit};
use crate::model::{Tone, agents::GroupState};
use crate::tokens::agent_panel::PAD;
use crate::tokens::trail as tokens;

/// The trail's views, and whether the panel is open.
pub(super) struct TrailViews {
    pub(super) host: Retained<EventView>,
    /// The hairline the step markers sit on.
    rail: Retained<Surface>,
    rows: RefCell<Vec<(Retained<NSTextField>, Retained<Surface>)>>,
    /// Open or folded, and how far back the human scrolled.
    view: Cell<TrailView>,
    /// Lines and rows of room at the last sync, for scrolling.
    extent: Cell<(usize, usize)>,
}

/// The column the step markers sit in.
const MARKER_COLUMN: f64 = 12.0;

/// A step's marker.
const STEP_MARK: f64 = 5.0;

/// A page's marker, a small square.
const PAGE_MARK: f64 = 7.0;

impl State {
    /// The broker reports a step an agent took in `tab`.
    pub(crate) fn agent_step(&mut self, tab: TabId, step: Step) {
        if let Err(error) = self.browser.push_step(tab, step) {
            tracing::debug!(%tab, %error, "step for a tab that is not an agent's");
            return;
        }
        if self.browser.active_tab().is_some_and(|t| t.id == tab) {
            let chrome = self.chrome_now();
            self.sync_pill(&chrome);
            self.sync_trail(&chrome);
        }
    }

    /// The human folded or opened the panel.
    pub(crate) fn toggle_trail(&mut self) {
        let mut view = self.ui.trail.view.get();
        view.toggle();
        self.ui.trail.view.set(view);
        tracing::debug!(open = view.is_open(), "agent panel toggled");
        self.render(ROWS_DURATION);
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

    /// True while the panel is open rather than folded.
    pub(super) fn trail_open(&self) -> bool {
        self.ui.trail.view.get().is_open()
    }

    /// Shows the active agent tab's steps in its open panel, or hides them.
    pub(super) fn sync_trail(&self, _chrome: &ChromeLayout) {
        let trail = &self.ui.trail;
        let panel = self.ui.pill.docked.get().filter(|(_, d)| *d == Dock::Open);
        let shown = self.browser.active_tab().and_then(|tab| {
            let agent = tab.agent.as_ref()?;
            Some((tab.id, agent, panel?.0))
        });
        let Some((tab, agent, panel)) = shown else {
            trail.host.setHidden(true);
            return;
        };
        let mut view = trail.view.get();
        view.show_tab(tab);
        trail.view.set(view);

        let live = self.appearance.tone(GroupState::of([&agent.control])) == Tone::Live;
        let lines = agent.trail.lines(&agent.name, live);
        let steps_top = self.steps_top();
        let room = (panel.height - steps_top - PAD).max(0.0);
        let fits = rows_that_fit(room);
        trail.extent.set((lines.len(), fits));
        let range = view.range(lines.len(), fits);
        let frame = Rect::new(panel.x, panel.y + steps_top, panel.width, room);
        trail.host.setFrame(ns_rect(frame));
        self.place_rows(&lines[range], frame.width, live);
        trail.host.setHidden(false);
    }

    /// Fills the rows with `lines`, making rows as needed and hiding spares.
    fn place_rows(&self, lines: &[Line], width: f64, live: bool) {
        let trail = &self.ui.trail;
        let mut rows = trail.rows.borrow_mut();
        while rows.len() < lines.len() {
            let row = label(self.mtm, "", text::BODY, Face::Ui, Color::Ink2);
            trail.host.addSubview(&row);
            let marker = Surface::new(self.mtm, Fill::Status(Color::Ink3), 0.0);
            marker.set_passive(true);
            trail.host.addSubview(&marker);
            rows.push((row, marker));
        }
        let rail_x = PAD + MARKER_COLUMN / 2.0;
        let text_x = PAD + MARKER_COLUMN + space::S12;
        for (i, (row, marker)) in rows.iter().enumerate() {
            let Some(line) = lines.get(i) else {
                row.setHidden(true);
                marker.setHidden(true);
                breathe(marker, false);
                continue;
            };
            let (style, tint) = look(line.kind);
            row.setFont(Some(&font(self.mtm, style, Face::Ui)));
            row.setTextColor(Some(&color(tint)));
            set_text(row, &line.text);
            row.setToolTip(Some(&NSString::from_str(&line.text)));
            // A handful of rows, so the cast is exact.
            #[allow(clippy::cast_precision_loss)]
            let y = i as f64 * tokens::ROW;
            let h = row.intrinsicContentSize().height.ceil();
            row.setFrame(ns_rect(Rect::new(
                text_x,
                y + ((tokens::ROW - h) / 2.0).round(),
                (width - text_x - PAD).max(0.0),
                h,
            )));
            row.setHidden(false);
            let (size, fill, round) = marker_of(line.kind);
            marker.set_fill(fill);
            marker.set_radius(round);
            marker.setFrame(ns_rect(Rect::new(
                (rail_x - size / 2.0).round(),
                (y + (tokens::ROW - size) / 2.0).round(),
                size,
                size,
            )));
            marker.setHidden(size == 0.0);
            breathe(marker, live && line.kind == LineKind::Latest);
        }
        // The rail runs from the first marker to the last.
        let first = lines.iter().position(|l| l.kind != LineKind::Earlier);
        let rail = &trail.rail;
        match first {
            Some(first) if lines.len() - first >= 2 => {
                #[allow(clippy::cast_precision_loss)]
                let (from, to) = (
                    first as f64 * tokens::ROW + tokens::ROW / 2.0,
                    (lines.len() - 1) as f64 * tokens::ROW + tokens::ROW / 2.0,
                );
                rail.setFrame(ns_rect(Rect::new(
                    rail_x - HAIRLINE / 2.0,
                    from,
                    HAIRLINE,
                    to - from,
                )));
                rail.setHidden(false);
            }
            _ => rail.setHidden(true),
        }
    }
}

/// The type and color a line shows in.
fn look(kind: LineKind) -> (TypeStyle, Color) {
    let medium = TypeStyle {
        weight: Weight::Medium,
        ..text::BODY
    };
    match kind {
        LineKind::Earlier | LineKind::Control => (text::SMALL, Color::Ink3),
        LineKind::Page => (medium, Color::Ink),
        LineKind::Step => (text::BODY, Color::Ink2),
        LineKind::Latest => (text::BODY, Color::Ink),
    }
}

/// A line's marker: its size, fill and corner radius. Earlier lines have none.
fn marker_of(kind: LineKind) -> (f64, Fill, f64) {
    match kind {
        LineKind::Earlier => (0.0, Fill::Clear, 0.0),
        LineKind::Page => (PAGE_MARK, Fill::Status(Color::Ink2), 2.0),
        LineKind::Step | LineKind::Control => {
            (STEP_MARK, Fill::Status(Color::Ink3), STEP_MARK / 2.0)
        }
        LineKind::Latest => (STATUS_DOT, Fill::Status(Color::Accent), STATUS_DOT / 2.0),
    }
}

/// The trail, in the agent panel. Hidden until an agent tab's panel is open.
pub(super) fn build_trail(
    mtm: MainThreadMarker,
    controller: &ChromeController,
    root: &NSView,
) -> TrailViews {
    // Takes clicks and scrolls, so they never reach the page.
    let host = EventView::new(mtm, Source::Trail, true, false);
    host.set_handler(handler(controller));
    host.setHidden(true);
    super::pill::dark(&host);
    let rail = Surface::new(mtm, Fill::Separator, 0.0);
    rail.set_passive(true);
    host.addSubview(&rail);
    root.addSubview(&host);
    TrailViews {
        host,
        rail,
        rows: RefCell::new(Vec::new()),
        view: Cell::new(TrailView::default()),
        extent: Cell::new((0, 0)),
    }
}
