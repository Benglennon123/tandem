//! The trail: what an agent did in its tab, step by step, in the agent panel.
//!
//! One line per step on a timeline, newest at the bottom. A hairline runs down
//! the markers. Pages head the steps taken on them, in ink with a square marker.
//! The latest step is in ink with the accent dot, which breathes while the agent
//! works. A long line wraps, never cut short. An ask the agent waits on has a
//! still `needs-you` dot, and the ask itself sits under it (`approval`). The model
//! is [`crate::model::trail`]. See ADR 0033 and ADR 0059.

use std::cell::{Cell, RefCell};

use tandem_core::trail::Step;

use super::*;
use crate::model::layout::Dock;
use crate::model::trail::{Line, LineKind, TrailView};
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
    /// Lines, and lines in view, at the last sync, for scrolling.
    extent: Cell<(usize, usize)>,
    /// Measures how tall a line wraps. Never on screen.
    measure: Retained<NSTextField>,
}

/// The column the step markers sit in.
const MARKER_COLUMN: f64 = 12.0;

/// A step's marker.
const STEP_MARK: f64 = 5.0;

/// A page's marker, a small square.
const PAGE_MARK: f64 = 7.0;

/// Where a line's text starts, after the marker column.
const TEXT_X: f64 = PAD + MARKER_COLUMN + space::S12;

impl State {
    /// The broker reports a step an agent took in `tab`.
    pub(crate) fn agent_step(&mut self, tab: TabId, step: Step) {
        self.chat_step(tab, &step);
        if let Err(error) = self.browser.push_step(tab, step) {
            tracing::debug!(%tab, %error, "step for a tab that is not an agent's");
            return;
        }
        if self.browser.active_tab().is_some_and(|t| t.id == tab) {
            let chrome = self.chrome_now();
            self.sync_pill(&chrome);
            self.sync_trail(&chrome);
            self.sync_chat(&chrome);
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
        let ask_views = &self.ui.approval.ask;
        let panel = self.ui.pill.docked.get().filter(|(_, d)| *d == Dock::Open);
        let shown = self.browser.active_tab().and_then(|tab| {
            let agent = tab.agent.as_ref()?;
            Some((tab.id, agent, panel?.0))
        });
        let shown = shown.filter(|_| self.steps_showing());
        let Some((tab, agent, panel)) = shown else {
            trail.host.setHidden(true);
            ask_views.hide();
            return;
        };
        let mut view = trail.view.get();
        view.show_tab(tab);
        trail.view.set(view);

        let live = self.appearance.tone(GroupState::of([&agent.control])) == Tone::Live;
        let lines = agent.lines(live);
        let steps_top = self.steps_top();
        let room = (panel.height - steps_top - PAD - self.chat_reserve()).max(0.0);
        let frame = Rect::new(panel.x, panel.y + steps_top, panel.width, room);
        let text_w = (frame.width - TEXT_X - PAD).max(0.0);
        // The ask sits under its line, so it counts as part of that line's height.
        let asking = lines.last().is_some_and(|l| l.kind == LineKind::Waiting);
        let ask_h = match agent.open_ask() {
            Some(ask) if asking => {
                ask_views.set(ask);
                ask_views.height(text_w)
            }
            _ => 0.0,
        };
        let newest = lines.len().saturating_sub(1);
        let range = view.range(lines.len(), room, |i| {
            self.line_height(&lines[i], text_w) + if i == newest { ask_h } else { 0.0 }
        });
        trail.extent.set((lines.len(), range.len()));
        trail.host.setFrame(ns_rect(frame));
        let bottom = self.place_rows(&lines[range.clone()], text_w, live);
        if ask_h > 0.0 && range.end == lines.len() {
            ask_views.place(TEXT_X, bottom, text_w);
        } else {
            ask_views.hide();
        }
        trail.host.setHidden(false);
    }

    /// How tall `line` stands across `width`: a row, and more for each line it
    /// wraps onto.
    fn line_height(&self, line: &Line, width: f64) -> f64 {
        let (style, _) = look(line.kind);
        let (one, all) = self.text_heights(style, &line.text, width);
        tokens::ROW + (all - one).max(0.0)
    }

    /// The height of one line of `style`, and of `text` wrapped across `width`.
    fn text_heights(&self, style: TypeStyle, text: &str, width: f64) -> (f64, f64) {
        let field = &self.ui.trail.measure;
        field.setFont(Some(&font(self.mtm, style, Face::Ui)));
        let bounds = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, 10_000.0));
        let height = |s: &str| {
            set_text(field, s);
            field
                .cell()
                .map_or(style.line, |c| c.cellSizeForBounds(bounds).height.ceil())
        };
        (height("x"), height(text))
    }

    /// Fills the rows with `lines`, making rows as needed and hiding spares.
    /// Returns where the last line's text ends, for the ask under it.
    fn place_rows(&self, lines: &[Line], text_w: f64, live: bool) -> f64 {
        let trail = &self.ui.trail;
        let mut rows = trail.rows.borrow_mut();
        while rows.len() < lines.len() {
            let row = NSTextField::wrappingLabelWithString(&NSString::from_str(""), self.mtm);
            row.setSelectable(false);
            row.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByWordWrapping);
            trail.host.addSubview(&row);
            let marker = Surface::new(self.mtm, Fill::Status(Color::Ink3), 0.0);
            marker.set_passive(true);
            trail.host.addSubview(&marker);
            rows.push((row, marker));
        }
        let rail_x = PAD + MARKER_COLUMN / 2.0;
        // The middle of each line's first row, for its marker and the rail.
        let mut middles = Vec::with_capacity(lines.len());
        let mut y = 0.0;
        let mut bottom = 0.0;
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
            let (one, all) = self.text_heights(style, &line.text, text_w);
            set_text(row, &line.text);
            let text_y = y + ((tokens::ROW - one) / 2.0).round();
            row.setFrame(ns_rect(Rect::new(TEXT_X, text_y, text_w, all)));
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
            if line.kind != LineKind::Earlier {
                middles.push(y + tokens::ROW / 2.0);
            }
            let extra = (all - one).max(0.0);
            bottom = text_y + all + space::S8;
            y += tokens::ROW + extra;
        }
        // The rail runs from the first marker to the last.
        let rail = &trail.rail;
        match (middles.first(), middles.last()) {
            (Some(&from), Some(&to)) if middles.len() >= 2 => {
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
        bottom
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
        LineKind::Waiting => (medium, Color::Ink),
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
        LineKind::Waiting => (STATUS_DOT, Fill::Status(Color::NeedsYou), STATUS_DOT / 2.0),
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
    // Hover on the ask's buttons.
    host.track_pointer();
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
        measure: NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm),
    }
}
