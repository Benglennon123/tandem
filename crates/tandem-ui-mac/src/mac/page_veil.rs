//! [`PageVeil`]: the page sheet over a new browser until its first page commits.
//!
//! The canvas Chromium paints under a page is always light, because a page that
//! sets no background is a light page (see [`crate::model::page`]). Before the
//! first page commits there is nothing to show, so the veil covers the browser
//! with the page sheet in the current appearance. In dark mode a new tab then
//! stays dark while it waits on the network, and a blank tab stays dark for good.
//!
//! The veil paints only. Clicks fall through to the browser. It lives in the
//! tab's view, so it hides and comes back with the tab.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message as _};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSView, NSWindowOrderingMode};

use super::style::{FADE_DURATION, animate_then, reduce_motion};
use super::views::{Fill, Surface};
use crate::tokens::motion::Ease;

/// The page sheet over a browser that has not shown a page yet.
pub struct PageVeil {
    /// The view the browser fills.
    page: Retained<NSView>,
    /// None once lifted.
    view: Option<Retained<Surface>>,
}

impl std::fmt::Debug for PageVeil {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageVeil")
            .field("lifted", &self.view.is_none())
            .finish_non_exhaustive()
    }
}

impl PageVeil {
    /// Covers `page`, the view a browser fills.
    #[must_use]
    pub fn cover(mtm: MainThreadMarker, page: &NSView) -> Self {
        let view = Surface::decoration(mtm, Fill::Page, 0.0);
        view.setFrame(page.bounds());
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        page.addSubview(&view);
        Self {
            page: page.retain(),
            view: Some(view),
        }
    }

    /// Puts the veil back on top. The browser adds its own view after the veil
    /// is made, so call this once the browser arrives.
    pub fn raise(&self) {
        if let Some(view) = &self.view {
            self.page
                .addSubview_positioned_relativeTo(view, NSWindowOrderingMode::Above, None);
        }
    }

    /// Fades the veil out and removes it.
    pub fn lift(mut self) {
        let Some(view) = self.view.take() else { return };
        // The short fade keeps the light canvas from popping in. Reduce Motion
        // removes the veil at once.
        if reduce_motion() {
            view.removeFromSuperview();
            return;
        }
        let fading = view.clone();
        animate_then(
            FADE_DURATION,
            Ease::In,
            move || fading.setAlphaValue(0.0),
            move || view.removeFromSuperview(),
        );
    }
}

impl Drop for PageVeil {
    fn drop(&mut self) {
        if let Some(view) = &self.view {
            view.removeFromSuperview();
        }
    }
}
