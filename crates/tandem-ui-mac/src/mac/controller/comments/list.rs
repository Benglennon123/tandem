//! The comment list: a card at the page's top right while comment mode is on.
//!
//! It lists this page's comments by their pin numbers, then the site's open ones
//! elsewhere, each with its element, its state and what the human can do. Words come
//! from [`crate::model::page_comments::rows`]. The human's words are ink. An agent's
//! activity, its state line and reply, is mono in the accent. Rows are rebuilt on each
//! change, since a page holds a handful of comments.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSButton, NSTextField, NSView, NSWindowOrderingMode};
use objc2_foundation::NSString;

use super::CommentsDelegate;
use super::card::word_button;
use crate::mac::style::{label, ns_rect, symbol};
use crate::mac::views::{Fill, Outline, Surface};
use crate::model::layout::Rect;
use crate::model::page_comments::rows::{self, Line, Row, Voice};
use crate::model::page_comments::{CommentAction, PageComments};
use crate::tokens::{Color, Face, Weight, radius, space, text};

/// Inside the card's edges.
const PAD: f64 = space::S12;
/// One line of `small` text.
const LINE: f64 = 16.0;
/// The row of action buttons.
const ACTIONS: f64 = 20.0;
/// Between rows.
const GAP: f64 = space::S12;
/// The tallest the list grows before it says how many more there are.
const MAX_HEIGHT: f64 = 560.0;

/// The list's views.
pub(super) struct CommentList {
    pub(super) host: Retained<Surface>,
    title: Retained<NSTextField>,
    hint: Retained<NSTextField>,
    close: Retained<NSButton>,
    /// The views of the rows, rebuilt on each change.
    rows: Vec<Retained<NSView>>,
    /// What each row button does, by its tag.
    pub(super) actions: Vec<(String, CommentAction)>,
}

impl CommentList {
    pub(super) fn new(
        mtm: MainThreadMarker,
        delegate: &CommentsDelegate,
        root: &NSView,
        above: &NSView,
    ) -> Self {
        let host = Surface::new(mtm, Fill::Sheet, radius::SHEET);
        host.set_shadow(true);
        // A `rule` hairline keeps the card's edge crisp on the page, as Glance's.
        host.set_outline(Some(Outline {
            color: Color::Rule,
            width: crate::tokens::HAIRLINE,
        }));
        host.setHidden(true);
        root.addSubview_positioned_relativeTo(&host, NSWindowOrderingMode::Below, Some(above));
        let title = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink3);
        let hint = label(mtm, rows::HINT, text::SMALL, Face::Ui, Color::Ink2);
        host.addSubview(&title);
        host.addSubview(&hint);
        let target: &AnyObject = delegate;
        // SAFETY: the delegate implements the action and outlives the button.
        let close = unsafe {
            match symbol("xmark", text::SMALL.size, Weight::Medium) {
                Some(image) => NSButton::buttonWithImage_target_action(
                    &image,
                    Some(target),
                    Some(sel!(leaveComments:)),
                    mtm,
                ),
                None => NSButton::buttonWithTitle_target_action(
                    &NSString::from_str("Close"),
                    Some(target),
                    Some(sel!(leaveComments:)),
                    mtm,
                ),
            }
        };
        close.setBordered(false);
        close.setContentTintColor(Some(&crate::mac::style::color(Color::Ink2)));
        close.setToolTip(Some(&NSString::from_str("Leave comment mode  ⎋")));
        host.addSubview(&close);
        Self {
            host,
            title,
            hint,
            close,
            rows: Vec::new(),
            actions: Vec::new(),
        }
    }

    /// Rebuilds the rows from `m` and returns the card's height.
    pub(super) fn fill(
        &mut self,
        mtm: MainThreadMarker,
        delegate: &CommentsDelegate,
        m: &PageComments,
        width: f64,
    ) -> f64 {
        for view in self.rows.drain(..) {
            view.removeFromSuperview();
        }
        self.actions.clear();
        crate::mac::style::set_text(&self.title, &rows::title(m));
        let inner = width - PAD * 2.0;
        self.title
            .setFrame(ns_rect(Rect::new(PAD, PAD, inner - 24.0, LINE)));
        self.close.setFrame(ns_rect(Rect::new(
            width - PAD - 20.0,
            PAD - 2.0,
            20.0,
            20.0,
        )));
        self.hint
            .setFrame(ns_rect(Rect::new(PAD, PAD + LINE + 2.0, inner, LINE)));
        let mut y = PAD + LINE * 2.0 + space::S12;
        let lines = rows::lines(m);
        if lines.is_empty() {
            let empty = label(mtm, rows::EMPTY, text::SMALL, Face::Ui, Color::Ink3);
            empty.setFrame(ns_rect(Rect::new(PAD, y, inner, LINE)));
            self.host.addSubview(&empty);
            self.rows
                .push(Retained::into_super(Retained::into_super(empty)));
            return y + LINE + PAD;
        }
        let total = lines.len();
        for (i, line) in lines.into_iter().enumerate() {
            let height = match &line {
                Line::Header(_) => LINE + space::S4,
                Line::Comment(r) => row_height(r),
            };
            if y + height > MAX_HEIGHT - LINE - PAD && i + 1 < total {
                let more = format!("{} more", total - i);
                let rest = label(mtm, &more, text::SMALL, Face::Ui, Color::Ink3);
                rest.setFrame(ns_rect(Rect::new(PAD, y, inner, LINE)));
                self.host.addSubview(&rest);
                self.rows
                    .push(Retained::into_super(Retained::into_super(rest)));
                y += LINE;
                break;
            }
            match line {
                Line::Header(words) => {
                    let header = label(mtm, &words, text::CAPTION, Face::Ui, Color::Ink3);
                    header.setFrame(ns_rect(Rect::new(PAD, y, inner, LINE)));
                    self.host.addSubview(&header);
                    self.rows
                        .push(Retained::into_super(Retained::into_super(header)));
                }
                Line::Comment(r) => self.add_row(mtm, delegate, &r, y, inner),
            }
            y += height;
        }
        y + PAD - GAP
    }

    fn add_row(
        &mut self,
        mtm: MainThreadMarker,
        delegate: &CommentsDelegate,
        r: &Row,
        top: f64,
        inner: f64,
    ) {
        let mut put = |view: Retained<NSView>| {
            self.host.addSubview(&view);
            self.rows.push(view);
        };
        let lead = 24.0;
        let mut y = top;
        if let Some(n) = r.number {
            let badge = label(mtm, &n.to_string(), text::CAPTION, Face::Ui, Color::Ink2);
            badge.setFrame(ns_rect(Rect::new(PAD, y + 1.0, lead, LINE)));
            put(Retained::into_super(Retained::into_super(badge)));
        }
        let x = PAD + lead;
        let w = inner - lead;
        let words = label(
            mtm,
            &r.text,
            text::BODY,
            Face::Ui,
            if r.done { Color::Ink2 } else { Color::Ink },
        );
        words.setFrame(ns_rect(Rect::new(x, y, w, 18.0)));
        put(Retained::into_super(Retained::into_super(words)));
        y += 18.0;
        let place = label(mtm, &r.place, text::SMALL, Face::Ui, Color::Ink3);
        place.setFrame(ns_rect(Rect::new(x, y, w, LINE)));
        put(Retained::into_super(Retained::into_super(place)));
        y += LINE;
        let (face, tone) = match r.voice {
            Voice::Agent => (Face::Mono, Color::Accent),
            Voice::Missing => (Face::Ui, Color::Ink2),
            Voice::Quiet => (Face::Ui, Color::Ink3),
        };
        let status = label(mtm, &r.status, text::SMALL, face, tone);
        status.setFrame(ns_rect(Rect::new(x, y, w, LINE)));
        put(Retained::into_super(Retained::into_super(status)));
        y += LINE;
        if let Some(reply) = &r.reply {
            let said = label(mtm, reply, text::SMALL, Face::Mono, Color::Accent);
            said.setFrame(ns_rect(Rect::new(x, y, w, LINE)));
            put(Retained::into_super(Retained::into_super(said)));
            y += LINE;
        }
        let target: &AnyObject = delegate;
        let mut bx = x - 4.0;
        for action in &r.actions {
            let title = rows::action_label(*action);
            let button = word_button(mtm, title, target, sel!(commentAction:), Color::Ink2);
            let tag = self.actions.len();
            self.actions.push((r.id.clone(), *action));
            button.setTag(isize::try_from(tag).unwrap_or(0));
            button.sizeToFit();
            let bw = button.frame().size.width;
            button.setFrame(ns_rect(Rect::new(bx, y + 2.0, bw, ACTIONS)));
            bx += bw + space::S4;
            put(Retained::into_super(Retained::into_super(button)));
        }
    }
}

/// How tall a row is.
fn row_height(r: &Row) -> f64 {
    let reply = if r.reply.is_some() { LINE } else { 0.0 };
    18.0 + LINE * 2.0 + reply + ACTIONS + space::S4 + GAP
}
