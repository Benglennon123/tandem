//! [`PageVeil`]: the page sheet over a new browser until its first page commits.
//!
//! The canvas Chromium paints under a page is always light, because a page that
//! sets no background is a light page (see [`crate::model::page`]). Before the
//! first page commits there is nothing to show, so the veil covers the browser
//! with the page sheet in the current appearance. In dark mode a new tab then
//! stays dark while it waits on the network, and a blank tab stays dark for good.
//!
//! A tab loading again after it was unloaded can instead be covered with its
//! last frame, so the human sees the page at once. That veil lifts when the new
//! page first paints, not when it commits, so the page sheet never flashes in
//! between. See `docs/adr/0061-last-frame-on-for-everyone.md`.
//!
//! The plain veil paints only. Clicks fall through to the browser. The picture
//! catches every click and scroll instead, since they would land on a page the
//! human cannot see yet, and reports them so the picture gives way. It dims
//! when the live page is late, then gives way to the sheet. The pointer over it
//! is the plain arrow, never a link's hand, since nothing under it can be
//! clicked yet. The veil lives in the tab's view, so it hides and comes back
//! with the tab.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _, Message as _};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSImage, NSImageScaling, NSImageView, NSView, NSWindowOrderingMode,
};
use objc2_foundation::{NSPoint, NSRect};
use objc2_quartz_core::CADisplayLink;

use super::cursor::{Cursor, set_cursor};
use super::style::{FADE_DURATION, animate, animate_then, reduce_motion};
use super::views::{EventView, Fill, Pointer, Source, Surface, ViewEvent};
use crate::tokens::last_frame::DIM_OPACITY;
use crate::tokens::motion::{BASE, Ease};

thread_local! {
    /// How many veils showed a last frame, for the instant benchmark's driver.
    static FRAME_COVERS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many veils have shown a last frame so far.
pub(crate) fn frame_covers() -> u64 {
    FRAME_COVERS.with(std::cell::Cell::get)
}

/// True when `page`, a view a browser fills, shows in dark mode, so its pages
/// draw their dark look.
#[must_use]
pub fn appears_dark(page: &NSView) -> bool {
    use objc2_app_kit::NSAppearanceCustomization as _;
    super::style::is_dark(&page.effectiveAppearance())
}

/// The page sheet over a browser that has not shown a page yet.
pub struct PageVeil {
    /// The view the browser fills.
    page: Retained<NSView>,
    /// None once lifted.
    view: Option<Retained<Surface>>,
    /// The last frame over the sheet, if it shows one.
    picture: Option<Retained<EventView>>,
    /// Stamps the frame that showed the picture, until the veil ends.
    stamp: Option<Retained<CADisplayLink>>,
}

impl std::fmt::Debug for PageVeil {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageVeil")
            .field("lifted", &self.view.is_none())
            .field("picture", &self.picture.is_some())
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
            picture: None,
            stamp: None,
        }
    }

    /// Covers `page` with its last frame, `jpeg`, over the page sheet, drawn
    /// from the top left at one point per image pixel. Falls back to the plain
    /// sheet if the image does not read. The picture keeps every click and
    /// scroll from the page below, and calls `touched` on a press or a scroll.
    #[must_use]
    pub fn cover_with_frame(
        mtm: MainThreadMarker,
        page: &NSView,
        jpeg: &[u8],
        touched: impl Fn() + 'static,
    ) -> Self {
        match super::Picture::lazy_image(jpeg) {
            Some(image) => Self::cover_with_image(mtm, page, &image, touched),
            None => Self::cover(mtm, page),
        }
    }

    /// Covers `page` with a picture of it, `image`, as
    /// [`PageVeil::cover_with_frame`] does. A [`super::Picture`] decoded ahead
    /// shows without decoding on the main thread.
    #[must_use]
    pub fn cover_with_image(
        mtm: MainThreadMarker,
        page: &NSView,
        image: &NSImage,
        touched: impl Fn() + 'static,
    ) -> Self {
        let mut veil = Self::cover(mtm, page);
        let Some(sheet) = &veil.view else {
            return veil;
        };
        let fill = NSAutoresizingMaskOptions::ViewWidthSizable
            | NSAutoresizingMaskOptions::ViewHeightSizable;
        // The sheet takes hits now, so its picture sees them.
        sheet.set_passive(false);
        let picture = EventView::new(mtm, Source::LastFrame, true, false);
        picture.setFrame(sheet.bounds());
        picture.setAutoresizingMask(fill);
        picture.set_handler(Box::new(move |_, event| {
            if matches!(
                event,
                ViewEvent::Pointer {
                    kind: Pointer::Moved,
                    ..
                }
            ) {
                set_cursor(Cursor::Arrow);
            }
            let press = matches!(
                event,
                ViewEvent::Pointer {
                    kind: Pointer::Down | Pointer::Secondary | Pointer::Middle,
                    ..
                } | ViewEvent::Scroll { .. }
            );
            if press {
                touched();
            }
            // Nothing passes on: it would act on a page not yet seen.
            true
        }));
        // The event view is flipped, so the picture pins to its top left.
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), image.size());
        let view = NSImageView::initWithFrame(NSImageView::alloc(mtm), frame);
        view.setImage(Some(image));
        view.setImageScaling(NSImageScaling::ScaleNone);
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewMaxYMargin | NSAutoresizingMaskOptions::ViewMaxXMargin,
        );
        picture.addSubview(&view);
        sheet.addSubview(&picture);
        picture.track_pointer();
        if pointer_inside(page) {
            set_cursor(Cursor::Arrow);
        }
        veil.picture = Some(picture);
        FRAME_COVERS.with(|n| n.set(n.get() + 1));
        veil.stamp = super::cover_watch::covered(page);
        veil
    }

    /// True while the veil shows a last frame.
    #[must_use]
    pub fn shows_frame(&self) -> bool {
        self.picture.is_some()
    }

    /// The live page is late: dims the picture into the sheet, so it cannot
    /// pass for the page. With Reduce Motion it dims at once.
    pub fn dim(&self) {
        let Some(picture) = &self.picture else { return };
        if reduce_motion() {
            picture.setAlphaValue(DIM_OPACITY);
            return;
        }
        let picture = picture.clone();
        animate(BASE, move || picture.setAlphaValue(DIM_OPACITY));
    }

    /// Takes the picture away and leaves the plain sheet, which lifts as for
    /// any new page. The sheet lets clicks through again.
    pub fn drop_frame(&mut self) {
        self.end_stamp();
        let Some(picture) = self.picture.take() else {
            return;
        };
        if let Some(sheet) = &self.view {
            sheet.set_passive(true);
        }
        if reduce_motion() {
            picture.removeFromSuperview();
            return;
        }
        let fading = picture.clone();
        animate_then(
            FADE_DURATION,
            Ease::In,
            move || fading.setAlphaValue(0.0),
            move || picture.removeFromSuperview(),
        );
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
        self.end_stamp();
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

impl PageVeil {
    /// Ends the link stamping the picture's frame, so it never outlives the view.
    fn end_stamp(&mut self) {
        if let Some(link) = self.stamp.take() {
            link.invalidate();
        }
    }
}

/// True when the pointer is over `page`.
fn pointer_inside(page: &NSView) -> bool {
    let Some(window) = page.window() else {
        return false;
    };
    let at = page.convertPoint_fromView(window.mouseLocationOutsideOfEventStream(), None);
    page.mouse_inRect(at, page.bounds())
}

impl Drop for PageVeil {
    fn drop(&mut self) {
        self.end_stamp();
        if let Some(view) = &self.view {
            view.removeFromSuperview();
        }
    }
}
