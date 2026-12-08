//! [`SwipeVeil`]: the picture of the page a history swipe goes to, drawn in
//! from the edge it comes from as the fingers move. See
//! [`crate::model::ghost_history::swipe`].
//!
//! It only paints. Every event passes on, so the swipe keeps reaching the page
//! and its gesture. With Reduce Motion it draws nothing: the step's own picture
//! shows when the swipe goes.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::{NSImage, NSImageScaling, NSImageView, NSView};
use objc2_foundation::{NSPoint, NSRect};

use super::style::{FADE_DURATION, animate_then, reduce_motion};
use crate::model::ghost_history::swipe::picture_left;
use crate::tokens::motion::Ease;

/// A history swipe's picture over a page.
#[derive(Debug)]
pub struct SwipeVeil {
    page: Retained<NSView>,
    view: Option<Retained<NSImageView>>,
    forward: bool,
}

impl SwipeVeil {
    /// Puts `image` at the edge of `page` a swipe `forward` or back comes from.
    #[must_use]
    pub fn new(mtm: MainThreadMarker, page: &NSView, image: &NSImage, forward: bool) -> Self {
        let view = (!reduce_motion()).then(|| {
            let frame = NSRect::new(NSPoint::new(0.0, 0.0), image.size());
            let view = NSImageView::initWithFrame(NSImageView::alloc(mtm), frame);
            view.setImage(Some(image));
            view.setImageScaling(NSImageScaling::ScaleNone);
            page.addSubview(&view);
            view
        });
        let veil = Self {
            page: page.into(),
            view,
            forward,
        };
        veil.set_progress(0.0);
        veil
    }

    /// Moves the picture to where a swipe at `progress` puts it.
    pub fn set_progress(&self, progress: f64) {
        let Some(view) = &self.view else { return };
        let bounds = self.page.bounds();
        let size = view.frame().size;
        let left = picture_left(progress, self.forward) * bounds.size.width;
        // Pinned to the page's top, as the page draws from there.
        let top = if self.page.isFlipped() {
            0.0
        } else {
            bounds.size.height - size.height
        };
        view.setFrameOrigin(NSPoint::new(left, top));
    }

    /// Takes the picture away: the swipe went, and the step covers the page
    /// itself, so it goes at once.
    pub fn remove(mut self) {
        if let Some(view) = self.view.take() {
            view.removeFromSuperview();
        }
    }

    /// The swipe was let go before it would go: the picture slides back out
    /// and fades.
    pub fn cancel(mut self) {
        let Some(view) = self.view.take() else { return };
        let width = self.page.bounds().size.width;
        let out = if self.forward { width } else { -width };
        let moving = view.clone();
        animate_then(
            FADE_DURATION,
            Ease::In,
            move || {
                moving.setFrameOrigin(NSPoint::new(out, moving.frame().origin.y));
                moving.setAlphaValue(0.0);
            },
            move || view.removeFromSuperview(),
        );
    }
}
