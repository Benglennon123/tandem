//! The mode pill: at the page's top centre while comment mode is on. It says what to
//! do, how many comments wait, which drops the list, and leaves the mode. It is the
//! human's, so it is paper and ink.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSButton, NSImageView, NSTextField, NSView};

use super::CommentsDelegate;
use super::parts::{card, symbol_button, word_button};
use crate::mac::style::{label, ns_rect, place_label, set_text, symbol_view, text_width};
use crate::mac::views::{Fill, Surface};
use crate::model::layout::Rect;
use crate::model::page_comments::{PageComments, pill, place};
use crate::tokens::{Color, Face, Weight, radius, space, text};

/// The symbol at the pill's left and its slot.
const ICON: f64 = 16.0;
/// The close button.
const CLOSE: f64 = 20.0;

/// The pill's views.
pub(super) struct Pill {
    pub(super) host: Retained<Surface>,
    icon: Retained<NSImageView>,
    hint: Retained<NSTextField>,
    rule: Retained<Surface>,
    count: Retained<NSButton>,
    chevron: Retained<NSButton>,
    close: Retained<NSButton>,
}

impl Pill {
    pub(super) fn new(
        mtm: MainThreadMarker,
        delegate: &CommentsDelegate,
        root: &NSView,
        above: &NSView,
    ) -> Self {
        let host = card(mtm, root, above, radius::CONTROL);
        let icon = symbol_view(
            mtm,
            "text.bubble",
            text::BODY.size,
            Weight::Medium,
            Color::Ink2,
        );
        host.addSubview(&icon);
        let hint = label(mtm, pill::HINT, text::BODY, Face::Ui, Color::Ink2);
        host.addSubview(&hint);
        let rule = Surface::new(mtm, Fill::Separator, 0.0);
        host.addSubview(&rule);
        let target: &AnyObject = delegate;
        let count = word_button(mtm, "", target, sel!(toggleList:), Color::Ink, text::BODY);
        let chevron = symbol_button(
            mtm,
            "chevron.down",
            "Comments on this site",
            target,
            sel!(toggleList:),
        );
        let close = symbol_button(mtm, "xmark", pill::LEAVE, target, sel!(leaveComments:));
        host.addSubview(&count);
        host.addSubview(&chevron);
        host.addSubview(&close);
        Self {
            host,
            icon,
            hint,
            rule,
            count,
            chevron,
            close,
        }
    }

    /// Updates the count and lays the pill out. Returns the width it needs.
    pub(super) fn fill(&self, m: &PageComments) -> f64 {
        self.count
            .setTitle(&objc2_foundation::NSString::from_str(&pill::count(m)));
        self.count.sizeToFit();
        set_text(&self.hint, pill::HINT);
        let h = place::PILL_HEIGHT;
        let mut x = space::S12;
        self.icon
            .setFrame(ns_rect(Rect::new(x, (h - ICON) / 2.0, ICON, ICON)));
        x += ICON + space::S8;
        let hint_w = text_width(&self.hint);
        place_label(&self.hint, x, hint_w, h);
        x += hint_w + space::S12;
        self.rule
            .setFrame(ns_rect(Rect::new(x, space::S8, 1.0, h - space::S16)));
        x += 1.0 + space::S8;
        let count_w = self.count.frame().size.width;
        self.count.setFrame(ns_rect(Rect::new(x, 0.0, count_w, h)));
        x += count_w;
        self.chevron
            .setFrame(ns_rect(Rect::new(x, (h - CLOSE) / 2.0, 14.0, CLOSE)));
        x += 14.0 + space::S8;
        self.close
            .setFrame(ns_rect(Rect::new(x, (h - CLOSE) / 2.0, CLOSE, CLOSE)));
        x + CLOSE + space::S8
    }
}
