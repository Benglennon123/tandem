//! The views of one closed tab's row: title, the quiet line, the age, and the
//! reopen button that takes the age's place on the highlighted row.

use std::cell::Cell;

use super::super::*;
use crate::model::closed_panel::CLOSED_ACTION;
use crate::model::closed_panel::CLOSED_AGE_WIDTH;

/// Top of a row's title.
const TITLE_Y: f64 = 3.0;
/// Top of a row's second line.
const LINE_Y: f64 = 19.0;

/// Views for one closed tab's row.
pub(super) struct RowViews {
    pub(super) root: Retained<Surface>,
    pub(super) title: Retained<NSTextField>,
    pub(super) line: Retained<NSTextField>,
    /// The line is in the agent's voice now.
    pub(super) agent: Cell<bool>,
    pub(super) age: Retained<NSTextField>,
    pub(super) button: Retained<Surface>,
}

pub(super) fn build_row(mtm: MainThreadMarker, parent: &NSView) -> RowViews {
    let root = Surface::new(
        mtm,
        Fill::Row {
            selected: false,
            hovered: false,
        },
        radius::ROW,
    );
    // Settled: the title a step quieter than an open tab's, until hovered.
    let title = label(mtm, "", text::BODY, Face::Ui, Color::Ink2);
    root.addSubview(&title);
    let line = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
    root.addSubview(&line);
    let age = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
    age.setAlignment(objc2_app_kit::NSTextAlignment::Right);
    root.addSubview(&age);
    let button = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
    let icon = symbol_view(
        mtm,
        "arrow.uturn.backward",
        ICON_TINY,
        Weight::Medium,
        Color::Ink2,
    );
    icon.setFrame(ns_rect(Rect::new(0.0, 0.0, CLOSED_ACTION, CLOSED_ACTION)));
    button.addSubview(&icon);
    button.setToolTip(Some(&NSString::from_str("Reopen")));
    button.setHidden(true);
    root.addSubview(&button);
    parent.addSubview(&root);
    RowViews {
        root,
        title,
        line,
        agent: Cell::new(false),
        age,
        button,
    }
}

/// Frames one row at `rect` in the list, its button at `button`.
pub(super) fn frame_row(row: &RowViews, rect: Rect, button: Rect) {
    if row.root.frame().size.width <= 0.0 {
        // A new row appears in place, never grows out of a corner.
        animate(0.0, || place_row(row, rect, button));
    } else {
        place_row(row, rect, button);
    }
}

fn place_row(row: &RowViews, rect: Rect, button: Rect) {
    row.root.setFrame(ns_rect(rect));
    let text_w = (rect.width - space::S8 - CLOSED_AGE_WIDTH - space::S8).max(0.0);
    row.title.setFrame(ns_rect(Rect::new(
        space::S8,
        TITLE_Y,
        text_w,
        text::BODY.line,
    )));
    row.line.setFrame(ns_rect(Rect::new(
        space::S8,
        LINE_Y,
        text_w,
        text::SMALL.line,
    )));
    place_label(
        &row.age,
        rect.width - space::S8 - CLOSED_AGE_WIDTH,
        CLOSED_AGE_WIDTH,
        rect.height,
    );
    row.button.setFrame(ns_rect(Rect::new(
        button.x - rect.x,
        button.y - rect.y,
        button.width,
        button.height,
    )));
}
