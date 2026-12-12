//! The list on the left: the site rules, connecting an agent, what needs the
//! human, this session's agents, and earlier tasks. Each agent shows its mark, its name, and its state
//! in mono. The rules are the human's, so their row stays in ink.

use objc2::MainThreadOnly;
use objc2::rc::Retained;

use super::super::pill::mark::MarkView;
use super::super::rows::STATUS_DOT;
use super::body::{Column, rect};
use super::{AgentsAction, when};
use crate::mac::style::{breathe, symbol_view};
use crate::mac::views::{Fill, Surface};
use crate::model::agent_center::{Dot, ListRow, Pick};
use crate::model::agent_mark::mark_for;
use crate::model::connect::{LIST_NOTE as CONNECT_NOTE, TITLE as CONNECT};
use crate::model::settings_page::ROW_HEIGHT;
use crate::model::site_rules::TITLE as RULES;
use crate::tokens::agents_page::{LIST_MARK, LIST_ROW};
use crate::tokens::{Color, Face, TypeStyle, Weight, radius, space, text};

/// Room at a row's left and right.
const INSET: f64 = space::S12;

/// Fills the list with `rows`. Returns its height.
pub(super) fn fill_list(col: &Column<'_>, rows: &[ListRow]) -> f64 {
    let w = col.width;
    let words_x = INSET + LIST_MARK + space::S12;
    let words_w = w - words_x - INSET;
    let medium = TypeStyle {
        weight: Weight::Medium,
        ..text::BODY
    };
    for (i, row) in rows.iter().enumerate() {
        match row {
            ListRow::Rules { picked } => {
                let words = ("list.bullet", RULES, "For every agent");
                own_row(col, *picked, words, Pick::Rules, (words_x, words_w));
            }
            ListRow::Connect { picked } => {
                let words = ("link", CONNECT, CONNECT_NOTE);
                own_row(col, *picked, words, Pick::Connect, (words_x, words_w));
            }
            ListRow::Heading(name) => {
                if i > 0 {
                    col.skip(space::S24);
                }
                col.text(
                    name,
                    INSET,
                    w - 2.0 * INSET,
                    text::CAPTION,
                    Face::Ui,
                    Color::Ink3,
                );
                col.skip(text::CAPTION.line + space::S8);
            }
            ListRow::NeedsYou {
                tab, text: line, ..
            } => {
                let y = col.y();
                let tile = tile(col, false, ROW_HEIGHT);
                dot(col, Dot::NeedsYou, INSET, y + ROW_HEIGHT / 2.0);
                // The agent's voice, in `needs-you`: why it waits.
                let x = INSET + STATUS_DOT + space::S8;
                col.text_at(
                    line,
                    (x, y + (ROW_HEIGHT - text::SMALL.line) / 2.0, w - x - INSET),
                    text::SMALL,
                    Face::Mono,
                    Color::NeedsYou,
                );
                col.press(&tile, AgentsAction::GoTo(*tab));
                col.skip(ROW_HEIGHT);
            }
            ListRow::Agent {
                id,
                name,
                title,
                status,
                dot: d,
                picked,
            } => {
                let y = col.y();
                let tile = tile(col, *picked, LIST_ROW);
                mark(col, name, y);
                let top = y + (LIST_ROW - medium.line - text::CAPTION.line) / 2.0;
                col.text_at(title, (words_x, top, words_w), medium, Face::Ui, Color::Ink);
                let tint = match d {
                    Dot::Working => Color::Accent,
                    Dot::NeedsYou => Color::NeedsYou,
                    Dot::Paused | Dot::None => Color::Ink3,
                };
                col.text_at(
                    status,
                    (words_x, top + medium.line, words_w),
                    text::CAPTION,
                    Face::Mono,
                    tint,
                );
                col.press(&tile, AgentsAction::Pick(Pick::Agent(*id)));
                col.skip(LIST_ROW + space::S4);
            }
            ListRow::Earlier {
                key,
                name,
                title,
                started,
                picked,
            } => {
                let y = col.y();
                let tile = tile(col, *picked, LIST_ROW);
                mark(col, name, y);
                let top = y + (LIST_ROW - text::BODY.line - text::CAPTION.line) / 2.0;
                let tint = if *picked { Color::Ink } else { Color::Ink2 };
                col.text_at(title, (words_x, top, words_w), text::BODY, Face::Ui, tint);
                col.text_at(
                    &when(*started),
                    (words_x, top + text::BODY.line, words_w),
                    text::CAPTION,
                    Face::Ui,
                    Color::Ink3,
                );
                col.press(&tile, AgentsAction::Pick(Pick::Earlier(key.clone())));
                col.skip(LIST_ROW + space::S4);
            }
        }
    }
    col.y()
}

/// A row for the human's own pane, in ink: its symbol, its name and a quiet line.
fn own_row(
    col: &Column<'_>,
    picked: bool,
    (symbol, name, note): (&str, &str, &str),
    pick: Pick,
    (words_x, words_w): (f64, f64),
) {
    let medium = TypeStyle {
        weight: Weight::Medium,
        ..text::BODY
    };
    let y = col.y();
    let tile = tile(col, picked, LIST_ROW);
    let icon = symbol_view(
        col.view().mtm(),
        symbol,
        text::BODY.size,
        Weight::Medium,
        Color::Ink2,
    );
    icon.setFrame(rect(
        INSET,
        y + (LIST_ROW - LIST_MARK) / 2.0,
        LIST_MARK,
        LIST_MARK,
    ));
    col.view().addSubview(&icon);
    let top = y + (LIST_ROW - medium.line - text::CAPTION.line) / 2.0;
    col.text_at(name, (words_x, top, words_w), medium, Face::Ui, Color::Ink);
    col.text_at(
        note,
        (words_x, top + medium.line, words_w),
        text::CAPTION,
        Face::Ui,
        Color::Ink3,
    );
    col.press(&tile, AgentsAction::Pick(pick));
    col.skip(LIST_ROW + space::S4);
}

/// A row's tile at the current line: `wash` when it is the one showing.
fn tile(col: &Column<'_>, picked: bool, height: f64) -> Retained<Surface> {
    let tile = Surface::new(
        col.view().mtm(),
        Fill::Result { selected: picked },
        radius::ROW,
    );
    tile.setFrame(rect(0.0, col.y(), col.width, height));
    col.view().addSubview(&tile);
    tile
}

/// The agent's mark at a list row's left.
fn mark(col: &Column<'_>, name: &str, y: f64) {
    let view = MarkView::new(col.view().mtm(), col.view(), false);
    view.show(
        col.view().mtm(),
        mark_for(name),
        INSET,
        y + (LIST_ROW - LIST_MARK) / 2.0,
        LIST_MARK,
    );
}

/// A status dot with its left at `x`, centred on `mid`: the accent breathing while
/// the agent works, still `needs-you` while it waits, still `ink-3` while paused.
fn dot(col: &Column<'_>, dot: Dot, x: f64, mid: f64) {
    let fill = match dot {
        Dot::Working => Color::Accent,
        Dot::NeedsYou => Color::NeedsYou,
        Dot::Paused => Color::Ink3,
        Dot::None => return,
    };
    let view = col.surface(
        rect(x, (mid - STATUS_DOT / 2.0).round(), STATUS_DOT, STATUS_DOT),
        Fill::Status(fill),
        STATUS_DOT / 2.0,
    );
    breathe(&view, dot == Dot::Working);
}
