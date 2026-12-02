//! The history: what the agent did, on a timeline as the agent panel draws it.
//!
//! Times run down the left, a hairline runs down the markers, and each run heads
//! its lines with a small tab. Pages have a square marker, steps a dot, and the
//! latest step the accent dot, which breathes while the agent works.

use objc2::rc::Retained;

use super::body::{Column, rect};
use super::{AgentsAction, AgentsView, clock, when};
use crate::mac::style::{breathe, text_width};
use crate::mac::views::{Fill, Surface};
use crate::model::agent_center::{BodyRow, HistoryKind};
use crate::tokens::agents_page::TIME;
use crate::tokens::{Color, Face, HAIRLINE, TypeStyle, Weight, radius, space, text};

/// The x of the hairline the markers sit on.
const RAIL: f64 = TIME + space::S4;
/// The x of each line's words.
const WORDS: f64 = TIME + space::S24;
/// A step's marker.
const STEP_MARK: f64 = 5.0;
/// A page's marker, a small square.
const PAGE_MARK: f64 = 7.0;
/// The latest step's marker.
const LATEST_MARK: f64 = 7.0;

/// The timeline being drawn: its hairline, and the last time it showed.
#[derive(Default)]
pub(super) struct Timeline {
    rail: Option<(Retained<Surface>, f64)>,
    last_marker: f64,
    last_clock: Option<String>,
}

impl Timeline {
    /// Draws one history row.
    pub(super) fn row(&mut self, col: &Column<'_>, row: &BodyRow, view: &AgentsView<'_>) {
        let w = col.width;
        match row {
            BodyRow::Task { started, .. } => {
                let words = when(*started);
                col.text(&words, 0.0, w, text::SMALL, Face::Ui, Color::Ink3);
                col.skip(text::SMALL.line + space::S12);
            }
            BodyRow::Earlier(n) => {
                let s = if *n == 1 { "line" } else { "lines" };
                let words = format!("{n} earlier {s}");
                col.text(
                    &words,
                    WORDS,
                    w - WORDS,
                    text::CAPTION,
                    Face::Ui,
                    Color::Ink3,
                );
                col.skip(text::CAPTION.line + space::S8);
            }
            BodyRow::Run { number, how, live } => self.run(col, *number, how, *live),
            BodyRow::Line {
                at,
                text: words,
                kind,
                latest,
                tab,
                ..
            } => {
                let (style, face, tint) = look(*kind, *latest);
                let height = style.line + space::S8;
                let y = col.y();
                let time = clock(*at);
                if self.last_clock.as_deref() != Some(time.as_str()) {
                    col.text_at(
                        &time,
                        (0.0, y + (height - text::CAPTION.line) / 2.0, TIME),
                        text::CAPTION,
                        Face::Mono,
                        Color::Ink3,
                    );
                    self.last_clock = Some(time);
                }
                let mid = y + height / 2.0;
                self.marker(col, *kind, *latest, mid);
                let field = col.text_at(
                    words,
                    (WORDS, y + (height - style.line) / 2.0, w - WORDS),
                    style,
                    face,
                    tint,
                );
                // A line in a tab still open takes the human there.
                if let Some(tab) = tab.filter(|t| (view.tab)(*t).is_some()) {
                    col.press(&field, AgentsAction::GoTo(tab));
                }
                col.skip(height);
            }
            BodyRow::Section(_) | BodyRow::Note(_) | BodyRow::Tab { .. } | BodyRow::Rule(_) => {}
        }
    }

    /// A run's tab: "Run 2" on `wash`, then how it went, in mono.
    fn run(&mut self, col: &Column<'_>, number: u32, how: &str, live: bool) {
        col.skip(space::S8);
        let medium = TypeStyle {
            weight: Weight::Medium,
            ..text::CAPTION
        };
        let height = medium.line + space::S8;
        let y = col.y();
        let tag = col.surface(
            rect(WORDS, y, 0.0, height),
            Fill::Result { selected: true },
            radius::CONTROL,
        );
        let name = col.text_at(
            &format!("Run {number}"),
            (WORDS + space::S8, y + space::S4, col.width),
            medium,
            Face::Ui,
            Color::Ink2,
        );
        let nw = text_width(&name);
        name.setFrame(rect(WORDS + space::S8, y + space::S4, nw, medium.line));
        tag.setFrame(rect(WORDS, y, nw + space::S16, height));
        let tint = if live { Color::Accent } else { Color::Ink3 };
        let hx = WORDS + nw + space::S16 + space::S8;
        col.text_at(
            how,
            (hx, y + space::S4, col.width - hx),
            text::CAPTION,
            Face::Mono,
            tint,
        );
        self.extend(col, y + height / 2.0);
        col.skip(height + space::S4);
    }

    /// A line's marker on the hairline, centred at `mid`.
    fn marker(&mut self, col: &Column<'_>, kind: HistoryKind, latest: bool, mid: f64) {
        let (size, fill, corner) = match kind {
            _ if latest => (LATEST_MARK, Fill::Status(Color::Accent), LATEST_MARK / 2.0),
            HistoryKind::Page => (PAGE_MARK, Fill::Status(Color::Ink2), 2.0),
            HistoryKind::Step | HistoryKind::Run | HistoryKind::Control => {
                (STEP_MARK, Fill::Status(Color::Ink3), STEP_MARK / 2.0)
            }
        };
        self.extend(col, mid);
        let x = RAIL + HAIRLINE / 2.0 - size / 2.0;
        let dot = col.surface(rect(x, mid - size / 2.0, size, size), fill, corner);
        breathe(&dot, latest);
    }

    /// Runs the hairline down to `y`, starting it there if it has not begun.
    fn extend(&mut self, col: &Column<'_>, y: f64) {
        if self.rail.is_none() {
            let rail = col.surface(rect(RAIL, y, HAIRLINE, 0.0), Fill::Separator, 0.0);
            self.rail = Some((rail, y));
        }
        self.last_marker = y;
    }

    /// Ends the hairline at the last marker.
    pub(super) fn end(&mut self, _col: &Column<'_>) {
        if let Some((rail, top)) = self.rail.take() {
            rail.setFrame(rect(RAIL, top, HAIRLINE, (self.last_marker - top).max(0.0)));
        }
        self.last_clock = None;
    }
}

/// The type, face and color a line shows in.
fn look(kind: HistoryKind, latest: bool) -> (TypeStyle, Face, Color) {
    match kind {
        _ if latest => (text::SMALL, Face::Mono, Color::Accent),
        HistoryKind::Page => (
            TypeStyle {
                weight: Weight::Medium,
                ..text::BODY
            },
            Face::Ui,
            Color::Ink,
        ),
        HistoryKind::Control => (text::SMALL, Face::Ui, Color::Ink3),
        HistoryKind::Step | HistoryKind::Run => (text::SMALL, Face::Mono, Color::Ink2),
    }
}
