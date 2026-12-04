//! The floating video's flight home: a clear window over the way from the
//! floating window to the page's sheet.
//!
//! The page takes its home size once, as the flight starts, so Chromium lays it
//! out one time. Core Animation then draws it small where the floating window
//! was and grows it onto the sheet, on the render server. Nothing lays out on
//! the way, so the motion keeps the display's pace.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _, Message as _};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSColor, NSPanel, NSView,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSValue};
use objc2_quartz_core::{
    CABasicAnimation, CALayer, CAMediaTiming as _, CAMediaTimingFunction, CATransform3D,
    NSValueCATransform3DAdditions as _,
};

use crate::mac::style::animate_then;
use crate::model::pip::{VideoSize, flight_scale, video_in};
use crate::tokens::motion::Ease;
use crate::tokens::radius;

/// `NSFloatingWindowLevel`, as the floating window has.
const FLOATING_LEVEL: isize = 3;

/// A page on its way home.
pub(super) struct Flight {
    panel: Retained<NSPanel>,
    page: Retained<NSView>,
}

impl Flight {
    /// Moves `page` into a clear window and grows it from `from`, where its video
    /// shows now, onto `home`, both in screen coordinates. Runs `done` once it
    /// lands.
    pub(super) fn start(
        mtm: MainThreadMarker,
        page: &NSView,
        from: NSRect,
        home: NSRect,
        video: VideoSize,
        duration: f64,
        done: impl Fn() + 'static,
    ) -> Self {
        let area = union(from, home);
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            area,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        // SAFETY: the panel is owned here, so AppKit must not free it on close.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(false);
        panel.setIgnoresMouseEvents(true);
        panel.setFloatingPanel(true);
        panel.setHidesOnDeactivate(false);
        panel.setLevel(FLOATING_LEVEL);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );

        // The clipper is the window's shape on the way; the stage is the page at
        // its home size, drawn smaller inside it.
        let local = |r: NSRect| {
            NSRect::new(
                NSPoint::new(r.origin.x - area.origin.x, r.origin.y - area.origin.y),
                r.size,
            )
        };
        let (start, end) = (local(from), local(home));
        let clipper = NSView::initWithFrame(NSView::alloc(mtm), end);
        clipper.setWantsLayer(true);
        let stage = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, end.size));
        stage.setWantsLayer(true);
        page.removeFromSuperview();
        page.setFrame(stage.bounds());
        page.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        stage.addSubview(page);
        clipper.addSubview(&stage);
        if let Some(content) = panel.contentView() {
            content.setWantsLayer(true);
            content.addSubview(&clipper);
        }
        panel.orderFrontRegardless();

        if let (Some(clip), Some(layer)) = (clipper.layer(), stage.layer()) {
            clip.setMasksToBounds(true);
            clip.setCornerRadius(radius::SHEET);
            let shown = video_in(end.size.width, end.size.height, video);
            let scale = flight_scale(start.size.width, start.size.height, shown);
            let anchor = anchor_in(&layer);
            // Where the stage's video center lands, small, in the clipper at the start.
            let center = (shown.x + shown.width / 2.0, shown.y + shown.height / 2.0);
            let shift = (
                start.size.width / 2.0 - anchor.0 - scale * (center.0 - anchor.0),
                start.size.height / 2.0 - anchor.1 - scale * (center.1 - anchor.1),
            );
            let from_transform = scaled(scale, shift);
            let a = clip.anchorPoint();
            let position = |r: NSRect| {
                NSPoint::new(
                    r.origin.x + a.x * r.size.width,
                    r.origin.y + a.y * r.size.height,
                )
            };
            let bounds = |r: NSRect| NSRect::new(NSPoint::ZERO, r.size);
            animate_then(
                duration,
                Ease::Out,
                || {
                    // SAFETY: each value matches the type of its key path.
                    unsafe {
                        tween(
                            &layer,
                            "transform",
                            &NSValue::valueWithCATransform3D(from_transform),
                            &NSValue::valueWithCATransform3D(scaled(1.0, (0.0, 0.0))),
                            duration,
                        );
                        tween(
                            &clip,
                            "bounds",
                            &NSValue::valueWithRect(bounds(start)),
                            &NSValue::valueWithRect(bounds(end)),
                            duration,
                        );
                        tween(
                            &clip,
                            "position",
                            &NSValue::valueWithPoint(position(start)),
                            &NSValue::valueWithPoint(position(end)),
                            duration,
                        );
                    }
                },
                done,
            );
        } else {
            done();
        }
        Self {
            panel,
            page: page.retain(),
        }
    }

    /// True while `page` is on its way home here.
    pub(super) fn holds(&self, page: &NSView) -> bool {
        std::ptr::eq(&*self.page, page)
    }

    /// Takes the page out and closes the window. The caller puts the page view
    /// back on its sheet, at the size it already has.
    pub(super) fn land(self) -> Retained<NSView> {
        self.page.removeFromSuperview();
        self.panel.orderOut(None);
        self.panel.close();
        self.page
    }
}

/// Animates `key` on `layer` from `from` to `to`, easing out. The layer's own
/// value is already `to`, so it stays there once the animation ends.
///
/// # Safety
///
/// `from` and `to` must be the type `key` takes.
unsafe fn tween(layer: &CALayer, key: &str, from: &NSValue, to: &NSValue, duration: f64) {
    let anim = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str(key)));
    // SAFETY: the caller passes values of the key path's type.
    unsafe {
        anim.setFromValue(Some(from));
        anim.setToValue(Some(to));
    }
    anim.setDuration(duration);
    let (x1, y1, x2, y2) = Ease::Out.points();
    anim.setTimingFunction(Some(&CAMediaTimingFunction::functionWithControlPoints(
        x1, y1, x2, y2,
    )));
    layer.addAnimation_forKey(&anim, Some(&NSString::from_str(key)));
}

/// A scale about the layer's anchor, then a move.
fn scaled(scale: f64, (dx, dy): (f64, f64)) -> CATransform3D {
    CATransform3D {
        m11: scale,
        m12: 0.0,
        m13: 0.0,
        m14: 0.0,
        m21: 0.0,
        m22: scale,
        m23: 0.0,
        m24: 0.0,
        m31: 0.0,
        m32: 0.0,
        m33: 1.0,
        m34: 0.0,
        m41: dx,
        m42: dy,
        m43: 0.0,
        m44: 1.0,
    }
}

/// The layer's anchor point, in its own coordinates.
fn anchor_in(layer: &CALayer) -> (f64, f64) {
    let a = layer.anchorPoint();
    let b = layer.bounds();
    (
        b.origin.x + a.x * b.size.width,
        b.origin.y + a.y * b.size.height,
    )
}

/// The smallest rectangle holding both.
fn union(a: NSRect, b: NSRect) -> NSRect {
    let x = a.origin.x.min(b.origin.x);
    let y = a.origin.y.min(b.origin.y);
    let right = (a.origin.x + a.size.width).max(b.origin.x + b.size.width);
    let top = (a.origin.y + a.size.height).max(b.origin.y + b.size.height);
    NSRect::new(NSPoint::new(x, y), NSSize::new(right - x, top - y))
}
