//! The list the pill's count drops: one line per comment, its pin number, its words
//! and a short state at the right. A row shows its comment on the page. Words come
//! from [`crate::model::page_comments::rows`]. What an agent did is mono in the
//! accent. Rows are rebuilt on each change, since a site holds a handful.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSButton, NSTextAlignment, NSView};
use objc2_foundation::NSString;

use super::CommentsDelegate;
use super::parts::{CARD_RADIUS, card, height_at, wrapped};
use crate::mac::style::{center_text, label, ns_rect, place_label, text_width};
use crate::mac::views::{Fill, Surface};
use crate::model::layout::Rect;
use crate::model::page_comments::PageComments;
use crate::model::page_comments::card::Voice;
use crate::model::page_comments::rows::{self, Line, Row};
use crate::tokens::{Color, Face, space, text};

/// One row.
const ROW: f64 = 32.0;
/// A header.
const HEADER: f64 = 28.0;
/// The number badge.
const BADGE: f64 = 20.0;
/// Where a row's words start.
const LEAD: f64 = space::S12 + BADGE + space::S8;
/// Above the first line and below the last.
const PAD: f64 = space::S4;
/// The most lines shown before "N more".
const MOST: usize = 12;

/// The list's views.
pub(super) struct CommentList {
    pub(super) host: Retained<Surface>,
    views: Vec<Retained<NSView>>,
    /// The comment each row shows, by its button's tag.
    pub(super) rows: Vec<String>,
}

impl CommentList {
    pub(super) fn new(mtm: MainThreadMarker, root: &NSView, above: &NSView) -> Self {
        Self {
            host: card(mtm, root, above, CARD_RADIUS),
            views: Vec::new(),
            rows: Vec::new(),
        }
    }

    fn put(&mut self, view: Retained<NSView>, frame: Rect) {
        view.setFrame(ns_rect(frame));
        self.host.addSubview(&view);
        self.views.push(view);
    }

    /// Rebuilds the rows from `m`, `width` wide, and returns the list's height.
    pub(super) fn fill(
        &mut self,
        mtm: MainThreadMarker,
        delegate: &CommentsDelegate,
        m: &PageComments,
        width: f64,
    ) -> f64 {
        for view in self.views.drain(..) {
            view.removeFromSuperview();
        }
        self.rows.clear();
        let lines = rows::lines(m);
        if lines.is_empty() {
            let empty = wrapped(mtm, rows::EMPTY, text::SMALL, Face::Ui, Color::Ink3, 2);
            let w = width - space::S12 * 2.0;
            let h = height_at(&empty, w);
            self.put(into_view(empty), Rect::new(space::S12, space::S12, w, h));
            return h + space::S12 * 2.0;
        }
        let mut y = PAD;
        let total = lines.len();
        for (i, line) in lines.into_iter().enumerate() {
            if i == MOST && total > MOST + 1 {
                let more = label(
                    mtm,
                    &format!("{} more", total - i),
                    text::SMALL,
                    Face::Ui,
                    Color::Ink3,
                );
                place_label(&more, LEAD, width - LEAD, ROW);
                let mut frame = more.frame();
                frame.origin.y += y;
                more.setFrame(frame);
                self.host.addSubview(&more);
                self.views.push(into_view(more));
                y += ROW;
                break;
            }
            match line {
                Line::Header(words) => {
                    let header = label(mtm, &words, text::CAPTION, Face::Ui, Color::Ink3);
                    self.put(
                        into_view(header),
                        Rect::new(space::S12, y + 10.0, width - 24.0, 16.0),
                    );
                    y += HEADER;
                }
                Line::Comment(r) => {
                    self.add_row(mtm, delegate, &r, y, width);
                    y += ROW;
                }
            }
        }
        y + PAD
    }

    fn add_row(
        &mut self,
        mtm: MainThreadMarker,
        delegate: &CommentsDelegate,
        r: &Row,
        y: f64,
        width: f64,
    ) {
        if let Some(n) = r.number {
            let badge = Surface::new(mtm, Fill::Badge, BADGE / 2.0);
            let number = label(mtm, &n.to_string(), text::CAPTION, Face::Ui, Color::Ink2);
            center_text(&number);
            place_label(&number, 0.0, BADGE, BADGE);
            badge.addSubview(&number);
            self.put(
                Retained::into_super(badge),
                Rect::new(space::S12, y + (ROW - BADGE) / 2.0, BADGE, BADGE),
            );
        }
        let right = if r.state.is_empty() {
            r.path.clone().unwrap_or_default()
        } else {
            r.state.clone()
        };
        let (face, tone) = match r.voice {
            Voice::Agent if !r.state.is_empty() => (Face::Mono, Color::Accent),
            Voice::Missing => (Face::Ui, Color::Ink2),
            _ => (Face::Ui, Color::Ink3),
        };
        let state = label(mtm, &right, text::SMALL, face, tone);
        state.setAlignment(NSTextAlignment::Right);
        let state_w = text_width(&state).min(width * 0.45);
        let x = width - space::S12 - state_w;
        place_label(&state, x, state_w, ROW);
        let mut frame = state.frame();
        frame.origin.y += y;
        state.setFrame(frame);
        self.host.addSubview(&state);
        self.views.push(into_view(state));

        let words = label(
            mtm,
            &r.text,
            text::BODY,
            Face::Ui,
            if r.done { Color::Ink2 } else { Color::Ink },
        );
        let w = (x - space::S8 - LEAD).max(0.0);
        place_label(&words, LEAD, w, ROW);
        let mut frame = words.frame();
        frame.origin.y += y;
        words.setFrame(frame);
        self.host.addSubview(&words);
        self.views.push(into_view(words));

        // A clear button over the whole row takes the click.
        let target: &AnyObject = delegate;
        // SAFETY: the delegate implements `listRow:` and outlives the button.
        let button = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(""),
                Some(target),
                Some(sel!(listRow:)),
                mtm,
            )
        };
        button.setBordered(false);
        button.setTag(isize::try_from(self.rows.len()).unwrap_or(0));
        button.setToolTip(Some(&NSString::from_str(if r.number.is_some() {
            "Show on the page"
        } else {
            "Go to its page"
        })));
        self.rows.push(r.id.clone());
        self.put(
            Retained::into_super(Retained::into_super(button)),
            Rect::new(0.0, y, width, ROW),
        );
    }
}

fn into_view(field: Retained<objc2_app_kit::NSTextField>) -> Retained<NSView> {
    Retained::into_super(Retained::into_super(field))
}
