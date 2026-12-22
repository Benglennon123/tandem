//! A tab's site icon on a card, or its letter until it has one.

use super::*;
use crate::model::Tab;

pub(super) struct TabIcon {
    image: Retained<NSImageView>,
    badge: Retained<Surface>,
    letter: Retained<NSTextField>,
}

impl TabIcon {
    /// An icon in `parent` at `at`.
    pub(super) fn new(mtm: MainThreadMarker, parent: &NSView, at: Rect) -> Self {
        let badge = Surface::new(mtm, Fill::Badge, BADGE_RADIUS);
        badge.setFrame(ns_rect(at));
        let letter = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink);
        center_text(&letter);
        place_label(&letter, 0.0, at.width, at.height);
        badge.addSubview(&letter);
        parent.addSubview(&badge);
        let image = NSImageView::initWithFrame(NSImageView::alloc(mtm), ns_rect(at));
        image.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        parent.addSubview(&image);
        Self {
            image,
            badge,
            letter,
        }
    }

    /// Shows `tab`, with the `icon` its row shows.
    pub(super) fn show(&self, tab: &Tab, icon: Option<&NSImage>) {
        self.image.setImage(icon);
        self.badge.setHidden(icon.is_some());
        set_text(&self.letter, &tab.badge().to_string());
    }
}
