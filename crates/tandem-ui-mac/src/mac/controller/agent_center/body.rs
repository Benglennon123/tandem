//! The agent column: its tabs now, the site rules slot, and its history, one row
//! under the next.

use std::cell::Cell;

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::cards::{note, rule, tab_card};
use super::page::{FIRST_ROW, Page};
use super::timeline::Timeline;
use super::{AgentsAction, AgentsView};
use crate::mac::settings::Flipped;
use crate::mac::style::label;
use crate::mac::views::{Fill, Surface};
use crate::model::agent_center::BodyRow;
use crate::tokens::{Color, Face, TypeStyle, Weight, space, text};

/// A column being filled, top down: the page it belongs to, its view and width.
pub(super) struct Column<'a> {
    page: &'a Page,
    view: &'a Flipped,
    pub(super) width: f64,
    y: Cell<f64>,
}

impl<'a> Column<'a> {
    /// An empty column. Clears whatever `view` held.
    pub(super) fn new(page: &'a Page, view: &'a Flipped, width: f64) -> Self {
        for old in view.subviews().iter() {
            old.removeFromSuperview();
        }
        Self {
            page,
            view,
            width,
            y: Cell::new(0.0),
        }
    }

    /// How far down the column is filled.
    pub(super) fn y(&self) -> f64 {
        self.y.get()
    }

    /// Moves down by `by`.
    pub(super) fn skip(&self, by: f64) {
        self.y.set(self.y.get() + by);
    }

    /// A one-line label at `x` on the current line, `width` wide.
    pub(super) fn text(
        &self,
        s: &str,
        x: f64,
        width: f64,
        style: TypeStyle,
        face: Face,
        tint: Color,
    ) -> Retained<NSTextField> {
        self.text_at(s, (x, self.y.get(), width), style, face, tint)
    }

    /// A one-line label with its top left at `x`, `y`, `width` wide.
    pub(super) fn text_at(
        &self,
        s: &str,
        (x, y, width): (f64, f64, f64),
        style: TypeStyle,
        face: Face,
        tint: Color,
    ) -> Retained<NSTextField> {
        let field = label(self.view.mtm(), s, style, face, tint);
        field.setFrame(rect(x, y, width.max(0.0), style.line));
        self.view.addSubview(&field);
        field
    }

    /// A flat shape at `frame`, under what is added after it.
    pub(super) fn surface(&self, frame: NSRect, fill: Fill, radius: f64) -> Retained<Surface> {
        let view = Surface::decoration(self.view.mtm(), fill, radius);
        view.setFrame(frame);
        self.view.addSubview(&view);
        view
    }

    /// Makes `view` a target that does `action` when pressed.
    pub(super) fn press(&self, view: &NSView, action: AgentsAction) {
        let mut presses = self.page.presses.borrow_mut();
        self.page.stage.target(FIRST_ROW + presses.len(), view);
        presses.push(action);
    }

    /// The view rows go in.
    pub(super) fn view(&self) -> &Flipped {
        self.view
    }
}

/// A rectangle with its top left at `x`, `y`.
pub(super) fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

/// Fills the column with `rows`. Returns its height.
pub(super) fn fill_body(col: &Column<'_>, rows: &[BodyRow], view: &AgentsView<'_>) -> f64 {
    let w = col.width;
    let mut timeline = Timeline::default();
    let heading = TypeStyle {
        weight: Weight::Medium,
        ..text::SMALL
    };
    for (i, row) in rows.iter().enumerate() {
        match row {
            BodyRow::Section(name) => {
                timeline.end(col);
                if i > 0 {
                    col.skip(space::S32);
                }
                col.text(name, 0.0, w, heading, Face::Ui, Color::Ink2);
                col.skip(heading.line + space::S12);
            }
            BodyRow::Note(words) => note(col, words),
            BodyRow::Tab {
                tab,
                state,
                waiting,
                latest,
                working,
                action,
            } => {
                let card = super::cards::TabCard {
                    tab: *tab,
                    state,
                    waiting: *waiting,
                    latest: latest.as_deref(),
                    working: *working,
                    action: *action,
                };
                tab_card(col, &card, view);
            }
            BodyRow::Rule(r) => rule(col, r),
            BodyRow::Task { .. }
            | BodyRow::Earlier(_)
            | BodyRow::Run { .. }
            | BodyRow::Line { .. } => timeline.row(col, row, view),
        }
    }
    timeline.end(col);
    col.y()
}
