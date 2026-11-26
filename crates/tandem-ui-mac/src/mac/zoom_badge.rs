//! The zoom indicator: a small pill at the page's top right corner that shows
//! the zoom level for a moment after it changes, when it is not 100 percent.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message as _};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSTextField, NSView};
use objc2_foundation::{NSArray, NSNumber, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{CAKeyframeAnimation, CAMediaTiming as _};

use super::style::{center_text, label, place_label, set_text, text_width};
use super::views::{Fill, Surface};
use crate::model::zoom;
use crate::tokens::{Color, Face, motion, radius, space, text};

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
        let pill = Surface::new(mtm, Fill::Sheet, radius::CONTROL);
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
        let Some(layer) = self.pill.layer() else {
            return;
        };
        let key = NSString::from_str(SHOW_KEY);
        layer.removeAnimationForKey(&key);
        if percent == zoom::DEFAULT {
            return;
        }
        set_text(&self.text, &zoom::label(percent));
        self.place();

        // Fade in, hold, fade out, all on the render server. The model value
        // stays at zero, so the badge is gone once the animation ends. Fades are
        // already the Reduce Motion form, so nothing moves.
        let fade = motion::FAST;
        let total = fade * 2.0 + HOLD;
        let anim = CAKeyframeAnimation::animationWithKeyPath(Some(&NSString::from_str("opacity")));
        let values: Vec<Retained<NSNumber>> = [0.0, 1.0, 1.0, 0.0]
            .into_iter()
            .map(NSNumber::new_f64)
            .collect();
        let times: Vec<Retained<NSNumber>> = [0.0, fade / total, 1.0 - fade / total, 1.0]
            .into_iter()
            .map(NSNumber::new_f64)
            .collect();
        // SAFETY: NSNumbers are valid values for an opacity animation. The
        // cast only forgets the element type, which setValues: does not name.
        unsafe {
            let values: Retained<NSArray> =
                Retained::cast_unchecked(NSArray::from_retained_slice(&values));
            anim.setValues(Some(&values));
        }
        anim.setKeyTimes(Some(&NSArray::from_retained_slice(&times)));
        anim.setDuration(total);
        layer.addAnimation_forKey(&anim, Some(&key));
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
