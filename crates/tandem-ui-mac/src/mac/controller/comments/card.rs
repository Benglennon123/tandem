//! The comment card, beside the element it is about. For a new comment: the
//! element's name, a field, and Save. For a comment the page has: its words, what an
//! agent did with it, one quiet action and a menu with the rest. Words come from
//! [`crate::model::page_comments::card`]. It is the human's, so it is paper and ink,
//! and only an agent's part is mono in the accent.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSFocusRingType, NSTextField, NSView};
use objc2_foundation::NSString;

use super::CommentsDelegate;
use super::parts::{CARD_RADIUS, card, height_at, symbol_button, word_button, wrapped};
use crate::mac::style::{
    center_text, color, font, label, ns_rect, place_label, set_text, text_width,
};
use crate::mac::views::{Fill, Surface};
use crate::model::layout::Rect;
use crate::model::page_comments::Draft;
use crate::model::page_comments::card::{self as words, Thread, Voice};
use crate::model::page_comments::place::CARD_WIDTH;
use crate::tokens::{Color, Face, radius, space, text};

/// Inside the card's edges.
const PAD: f64 = space::S12;
/// The close button and the menu button.
const BUTTON: f64 = 20.0;
/// The field's well.
const WELL: f64 = 30.0;
/// The number badge.
const BADGE: f64 = 18.0;

/// The card's views. The field lives as long as the card, so it keeps the keys.
pub(super) struct CommentCard {
    pub(super) host: Retained<Surface>,
    well: Retained<Surface>,
    pub(super) field: Retained<NSTextField>,
    problem: Retained<NSTextField>,
    views: Vec<Retained<NSView>>,
}

impl CommentCard {
    pub(super) fn new(
        mtm: MainThreadMarker,
        delegate: &CommentsDelegate,
        root: &NSView,
        above: &NSView,
    ) -> Self {
        let host = card(mtm, root, above, CARD_RADIUS);
        let well = Surface::new(mtm, Fill::Bar, radius::CONTROL);
        host.addSubview(&well);
        let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), ns_rect(Rect::default()));
        field.setBezeled(false);
        field.setBordered(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setFont(Some(&font(mtm, text::BODY, Face::Ui)));
        field.setTextColor(Some(&color(Color::Ink)));
        field.setPlaceholderString(Some(&NSString::from_str(words::PLACEHOLDER)));
        field.setUsesSingleLineMode(true);
        if let Some(cell) = field.cell() {
            cell.setScrollable(true);
            cell.setWraps(false);
        }
        // SAFETY: the delegate lives as long as the window's comment views.
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(delegate))) };
        host.addSubview(&field);
        let problem = label(mtm, "", text::SMALL, Face::Ui, Color::Danger);
        host.addSubview(&problem);
        Self {
            host,
            well,
            field,
            problem,
            views: Vec::new(),
        }
    }

    fn clear(&mut self) {
        for view in self.views.drain(..) {
            view.removeFromSuperview();
        }
        set_text(&self.problem, "");
    }

    fn put(&mut self, view: Retained<NSView>, frame: Rect) {
        view.setFrame(ns_rect(frame));
        self.host.addSubview(&view);
        self.views.push(view);
    }

    fn header(
        &mut self,
        mtm: MainThreadMarker,
        delegate: &CommentsDelegate,
        number: Option<usize>,
        element: &str,
    ) {
        let target: &AnyObject = delegate;
        let mut x = PAD;
        if let Some(n) = number {
            let badge = Surface::new(mtm, Fill::Badge, BADGE / 2.0);
            let digits = label(mtm, &n.to_string(), text::CAPTION, Face::Ui, Color::Ink2);
            center_text(&digits);
            place_label(&digits, 0.0, BADGE, BADGE);
            badge.addSubview(&digits);
            self.put(
                Retained::into_super(badge),
                Rect::new(x, PAD + 1.0, BADGE, BADGE),
            );
            x += BADGE + space::S8;
        }
        let name = label(mtm, element, text::SMALL, Face::Ui, Color::Ink3);
        let w = CARD_WIDTH - x - PAD - BUTTON - space::S4;
        place_label(&name, x, w, BADGE);
        let mut frame = name.frame();
        frame.origin.y += PAD + 1.0;
        name.setFrame(frame);
        self.host.addSubview(&name);
        self.views
            .push(Retained::into_super(Retained::into_super(name)));
        let close = symbol_button(mtm, "xmark", "Close  ⎋", target, sel!(closeCard:));
        self.put(
            Retained::into_super(Retained::into_super(close)),
            Rect::new(CARD_WIDTH - PAD - BUTTON + 4.0, PAD, BUTTON, BUTTON),
        );
    }

    /// Shows the card for a new comment on `draft`'s element, with the field empty.
    /// Returns its height.
    pub(super) fn fill_new(
        &mut self,
        mtm: MainThreadMarker,
        delegate: &CommentsDelegate,
        draft: &Draft,
    ) -> f64 {
        self.clear();
        self.header(mtm, delegate, None, &draft.label);
        self.field.setStringValue(&NSString::from_str(""));
        self.well.setHidden(false);
        self.field.setHidden(false);
        let inner = CARD_WIDTH - PAD * 2.0;
        let mut y = PAD + BADGE + space::S8;
        self.well.setFrame(ns_rect(Rect::new(PAD, y, inner, WELL)));
        self.field.setFrame(ns_rect(Rect::new(
            PAD + space::S8,
            y + 4.0,
            inner - space::S16,
            WELL - 8.0,
        )));
        y += WELL + space::S8;
        self.problem
            .setFrame(ns_rect(Rect::new(PAD, y, inner, 16.0)));
        let target: &AnyObject = delegate;
        let hint = label(mtm, words::HINT, text::CAPTION, Face::Ui, Color::Ink3);
        let save = word_button(
            mtm,
            "Save",
            target,
            sel!(saveComment:),
            Color::Ink,
            text::BODY,
        );
        save.sizeToFit();
        let save_w = save.frame().size.width;
        let footer = y;
        self.put(
            Retained::into_super(Retained::into_super(save)),
            Rect::new(CARD_WIDTH - PAD - save_w + 4.0, footer, save_w, BUTTON),
        );
        let hint_w = text_width(&hint);
        place_label(&hint, PAD, hint_w, BUTTON);
        let mut frame = hint.frame();
        frame.origin.y += footer;
        hint.setFrame(frame);
        self.host.addSubview(&hint);
        self.views
            .push(Retained::into_super(Retained::into_super(hint)));
        footer + BUTTON + PAD
    }

    /// A line under the field, such as why the comment was not saved. The hint and
    /// Save move down to make room.
    pub(super) fn say(&self, problem: &str) {
        set_text(&self.problem, problem);
    }

    /// Shows the card for a comment the page has. Returns its height.
    pub(super) fn fill_thread(
        &mut self,
        mtm: MainThreadMarker,
        delegate: &CommentsDelegate,
        t: &Thread,
    ) -> f64 {
        self.clear();
        self.well.setHidden(true);
        self.field.setHidden(true);
        self.header(mtm, delegate, t.number, &t.element);
        let inner = CARD_WIDTH - PAD * 2.0;
        let mut y = PAD + BADGE + space::S8;
        if let Some(by) = &t.by {
            let line = label(mtm, by, text::SMALL, Face::Mono, Color::Accent);
            self.put(
                Retained::into_super(Retained::into_super(line)),
                Rect::new(PAD, y, inner, 16.0),
            );
            y += 16.0 + space::S4;
        }
        let tone = if t.done { Color::Ink2 } else { Color::Ink };
        let said = wrapped(mtm, &t.text, text::BODY, Face::Ui, tone, 6);
        let h = height_at(&said, inner);
        self.put(
            Retained::into_super(Retained::into_super(said)),
            Rect::new(PAD, y, inner, h),
        );
        y += h + space::S8;
        if let Some((status, voice)) = &t.status {
            let (face, tone) = match voice {
                Voice::Agent => (Face::Mono, Color::Accent),
                Voice::Missing => (Face::Ui, Color::Ink2),
                Voice::Quiet => (Face::Ui, Color::Ink3),
            };
            let line = label(mtm, status, text::SMALL, face, tone);
            self.put(
                Retained::into_super(Retained::into_super(line)),
                Rect::new(PAD, y, inner, 16.0),
            );
            y += 16.0 + space::S4;
        }
        if let Some(reply) = &t.reply {
            let said = wrapped(mtm, reply, text::SMALL, Face::Mono, Color::Accent, 6);
            let h = height_at(&said, inner);
            self.put(
                Retained::into_super(Retained::into_super(said)),
                Rect::new(PAD, y, inner, h),
            );
            y += h + space::S4;
        }
        y += space::S4;
        let target: &AnyObject = delegate;
        let primary = word_button(
            mtm,
            words::primary_label(t.primary),
            target,
            sel!(commentPrimary:),
            Color::Ink,
            text::BODY,
        );
        primary.sizeToFit();
        let w = primary.frame().size.width;
        self.put(
            Retained::into_super(Retained::into_super(primary)),
            Rect::new(PAD, y, w, BUTTON),
        );
        let more = symbol_button(mtm, "ellipsis", "More", target, sel!(commentMenu:));
        self.put(
            Retained::into_super(Retained::into_super(more)),
            Rect::new(CARD_WIDTH - PAD - BUTTON + 4.0, y, BUTTON, BUTTON),
        );
        y + BUTTON + PAD
    }

    pub(super) fn hide(&self) {
        self.host.setHidden(true);
    }
}
