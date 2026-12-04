//! The progress ring on the downloads button: a `rule` track that fills
//! clockwise from the top as bytes arrive, around a small down arrow. Ink for
//! yours, the accent when every running download is an agent's.
//!
//! It fills, it never spins, so it is not a loop. With no known size it shows
//! the track alone. Reduce Motion sets each new length at once.

use std::cell::Cell;
use std::f64::consts::{FRAC_PI_2, TAU};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::{NSAppearanceCustomization as _, NSImageView, NSView};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGMutablePath;
use objc2_foundation::NSRect;
use objc2_quartz_core::{CAShapeLayer, CATransaction, kCALineCapRound};

use crate::mac::style::{color, is_dark, ns_rect, reduce_motion, resolved, symbol_view};
use crate::model::downloads::Ring;
use crate::model::layout::Rect;
use crate::tokens::{Color, Weight, download_ring};

/// The ring and its arrow, laid over a button. Hidden while nothing runs.
pub(in crate::mac::controller) struct ProgressRing {
    view: Retained<NSView>,
    track: Retained<CAShapeLayer>,
    arc: Retained<CAShapeLayer>,
    arrow: Retained<NSImageView>,
    /// The tint drawn now, so a progress report does not redo the colors.
    tint: Cell<Option<(Color, bool)>>,
}

impl ProgressRing {
    /// A hidden ring inside `parent`.
    pub(in crate::mac::controller) fn new(mtm: MainThreadMarker, parent: &NSView) -> Self {
        let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        view.setWantsLayer(true);
        let track = CAShapeLayer::new();
        let arc = CAShapeLayer::new();
        for shape in [&track, &arc] {
            shape.setFillColor(None);
            shape.setLineWidth(download_ring::LINE);
            // SAFETY: reading an immutable framework constant.
            shape.setLineCap(unsafe { kCALineCapRound });
            if let Some(layer) = view.layer() {
                layer.addSublayer(shape);
            }
        }
        arc.setStrokeEnd(0.0);
        let arrow = symbol_view(
            mtm,
            "arrow.down",
            download_ring::ARROW,
            Weight::Medium,
            Color::Ink2,
        );
        view.addSubview(&arrow);
        view.setHidden(true);
        parent.addSubview(&view);
        Self {
            view,
            track,
            arc,
            arrow,
            tint: Cell::new(None),
        }
    }

    /// True while the ring shows.
    pub(in crate::mac::controller) fn is_shown(&self) -> bool {
        !self.view.isHidden()
    }

    /// Centres the ring in a button `size` points square.
    pub(in crate::mac::controller) fn place(&self, size: f64) {
        let d = download_ring::SIZE;
        let at = ((size - d) / 2.0).round();
        self.view.setFrame(ns_rect(Rect::new(at, at, d, d)));
        let a = download_ring::ARROW + 2.0;
        let inner = ((d - a) / 2.0).round();
        self.arrow.setFrame(ns_rect(Rect::new(inner, inner, a, a)));
        let bounds = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(d, d));
        let path = circle(d);
        for shape in [&self.track, &self.arc] {
            shape.setFrame(bounds);
            shape.setPath(Some(&path));
        }
    }

    /// Shows `ring`, or hides the ring for `None`.
    pub(in crate::mac::controller) fn show(&self, ring: Option<Ring>) {
        let Some(ring) = ring else {
            self.view.setHidden(true);
            return;
        };
        let tint = if ring.agent {
            Color::Accent
        } else {
            Color::Ink2
        };
        let dark = is_dark(&self.view.effectiveAppearance());
        if self.tint.replace(Some((tint, dark))) != Some((tint, dark)) {
            self.track
                .setStrokeColor(Some(&resolved(Color::Rule, dark, 1.0).CGColor()));
            self.arc
                .setStrokeColor(Some(&resolved(tint, dark, 1.0).CGColor()));
            self.arrow.setContentTintColor(Some(&color(tint)));
        }
        let appearing = self.view.isHidden();
        self.view.setHidden(false);
        // A ring that just appeared starts at its length. After that the
        // layer's own short animation carries it, unless Reduce Motion is on.
        CATransaction::begin();
        CATransaction::setDisableActions(appearing || reduce_motion());
        self.arc.setStrokeEnd(ring.fraction.unwrap_or(0.0));
        CATransaction::commit();
    }
}

/// A circle `size` points across, inset by half the line, that starts at the top
/// and runs clockwise, so the stroke fills the way a clock hand moves.
fn circle(size: f64) -> CFRetained<CGMutablePath> {
    let path = CGMutablePath::new();
    let c = size / 2.0;
    let r = c - download_ring::LINE / 2.0;
    // SAFETY: a null transform is allowed, and the path is ours.
    unsafe {
        CGMutablePath::add_arc(
            Some(&path),
            std::ptr::null(),
            c,
            c,
            r,
            FRAC_PI_2,
            FRAC_PI_2 - TAU,
            true,
        );
    }
    path
}
