//! The zoom indicator: a small pill at the page's top right corner that shows
//! the zoom level for a moment after it changes, when it is not 100 percent.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message as _};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::style::{center_text, flash, label, place_label, set_text, text_width};
use super::views::{Fill, Surface};
use crate::model::zoom;
use crate::tokens::{Color, Face, radius, space, text};

/// How long the indicator stays fully visible, between its fades.
const HOLD: f64 = 1.2;

/// Key of the show animation on the badge's layer.
const SHOW_KEY: &str = "tandem.zoom";

/// Brief zoom level indicator laid over a page view.
pub struct ZoomBadge {
    page: Retained<NSView>,
    pill: Retained<Surface>,
    text: Retained<NSTextField>,
}

impl std::fmt::Debug for ZoomBadge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZoomBadge").finish_non_exhaustive()
    }
}

impl ZoomBadge {
    /// Builds a hidden badge and adds it on top of `page`. It keeps to the top
    /// right corner as `page` resizes.
    #[must_use]
    pub fn new(mtm: MainThreadMarker, page: &NSView) -> Self {
        let pill = Surface::decoration(mtm, Fill::Sheet, radius::CONTROL);
        pill.set_shadow(true);
        pill.setAlphaValue(0.0);
        let text = label(mtm, "", text::SMALL, Face::Ui, Color::Ink2);
        center_text(&text);
        pill.addSubview(&text);
        page.addSubview(&pill);
        Self {
            page: page.retain(),
            pill,
            text,
        }
    }

    /// Shows `percent` for a moment, then fades out. At 100 percent it hides at once.
    pub fn show(&self, percent: u32) {
        if percent == zoom::DEFAULT {
            if let Some(layer) = self.pill.layer() {
                layer.removeAnimationForKey(&NSString::from_str(SHOW_KEY));
            }
            return;
        }
        set_text(&self.text, &zoom::label(percent));
        self.place();
        flash(&self.pill, SHOW_KEY, HOLD);
    }

    /// Sizes the pill to its text and pins it to the parent's top right.
    fn place(&self) {
        let height = space::S24;
        let width = (text_width(&self.text) + space::S12 * 2.0).ceil();
        place_label(&self.text, 0.0, width, height);
        let parent = self.page.bounds().size;
        let flipped = self.page.isFlipped();
        let x = parent.width - width - space::S12;
        let (y, edge) = if flipped {
            (space::S12, NSAutoresizingMaskOptions::ViewMaxYMargin)
        } else {
            (
                parent.height - height - space::S12,
                NSAutoresizingMaskOptions::ViewMinYMargin,
            )
        };
        self.pill
            .setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin | edge);
        self.pill
            .setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)));
        // Stay above views the page added after the badge, such as CEF's.
        self.pill.removeFromSuperview();
        self.page.addSubview(&self.pill);
    }
}
