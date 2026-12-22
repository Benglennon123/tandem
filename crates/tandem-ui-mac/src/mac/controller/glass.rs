//! The glass in the active tab while the sidebar floats over the page.
//!
//! The sidebar's paper has a real hole where the active tab is. Behind the hole sit
//! the system's clear glass, which softens the live page, and the page's own color
//! over it at `tab-glass`, so the title reads. In Ink a hairline runs around the
//! hole, on from the sidebar's edge. The hole's outline is `model::layout::hole_path`. Beside the page nothing is behind the sidebar, so
//! the tab is solid there, see `cut`.

use std::cell::Cell;

use objc2::runtime::{AnyClass, AnyObject};
use objc2_app_kit::{
    NSAnimationContext, NSAppearanceCustomization, NSGlassEffectView, NSGlassEffectViewStyle,
};
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{CGColor, CGMutablePath, CGPath};
use objc2_quartz_core::{CABasicAnimation, CAMediaTiming as _, CAShapeLayer, kCAFillRuleEvenOdd};

use super::*;
use crate::mac::path::cg_path;
use crate::model::Space;
use crate::model::see_through::glass_tint;
use crate::tokens::{Rgb, TAB_GLASS};

/// How far the glass runs on past the hole, so its bright rim never shows.
const PAST: f64 = 40.0;

/// Key of the hole's morph from one tab to another.
const MORPH_KEY: &str = "tandem.glass.morph";

/// The sidebar's paper, and what shows through the hole in it.
pub(super) struct Glass {
    /// Clips the glass to the hole's bounds, so it ends at the sidebar's edge.
    clip: Retained<Surface>,
    /// The system's glass. None before macOS 26, where the page shows unsoftened.
    pane: Option<Retained<NSGlassEffectView>>,
    tint: Retained<Surface>,
    /// The sidebar's background.
    pub(super) paper: Retained<Surface>,
    mask: Retained<CAShapeLayer>,
    /// The hairline around the hole in Ink, in the paper.
    rim: Retained<Surface>,
    /// The rim's line, along the hole's outline.
    rim_line: Retained<CAShapeLayer>,
    /// True while the paper has a hole that may morph.
    open: Cell<bool>,
}

impl Glass {
    /// Whole paper in `host`, behind the views added after it.
    pub(super) fn new(mtm: MainThreadMarker, host: &NSView) -> Self {
        let clip = Surface::decoration(mtm, Fill::Clear, 0.0);
        clip.set_clips(true);
        clip.setHidden(true);
        let pane = AnyClass::get(c"NSGlassEffectView").map(|_| {
            let pane = NSGlassEffectView::new(mtm);
            pane.setStyle(NSGlassEffectViewStyle::Clear);
            clip.addSubview(&pane);
            pane
        });
        let tint = Surface::decoration(mtm, Fill::Sheet, 0.0);
        tint.setAlphaValue(TAB_GLASS);
        clip.addSubview(&tint);
        host.addSubview(&clip);
        let paper = Surface::decoration(mtm, Fill::Paper, 0.0);
        host.addSubview(&paper);
        let mask = CAShapeLayer::new();
        // SAFETY: reading an immutable framework constant.
        mask.setFillRule(unsafe { kCAFillRuleEvenOdd });
        let rim = Surface::decoration(mtm, Fill::FloatEdge, 0.0);
        rim.setAutoresizingMask(fill_mask());
        rim.setHidden(true);
        paper.addSubview(&rim);
        let rim_line = CAShapeLayer::new();
        rim_line.setFillColor(None);
        rim_line.setStrokeColor(Some(&CGColor::new_generic_gray(0.0, 1.0)));
        // The hole takes the half of the line inside it.
        rim_line.setLineWidth(2.0 * HAIRLINE);
        rim.set_mask(Some(&rim_line));
        Self {
            clip,
            pane,
            tint,
            paper,
            mask,
            rim,
            rim_line,
            open: Cell::new(false),
        }
    }

    /// Makes the paper whole.
    pub(super) fn close(&self) {
        self.clip.setHidden(true);
        self.paper.set_mask(None);
        self.rim.setHidden(true);
        self.open.set(false);
    }

    /// Colors the glass like the page, or like the sheet while it is not known.
    fn set_seen(&self, page: Option<Rgb>) {
        let (fill, opacity) = page.map_or((Fill::Sheet, TAB_GLASS), |page| {
            let (tint, opacity) = glass_tint(page);
            (Fill::Seen(tint), opacity)
        });
        self.tint.set_fill(fill);
        self.tint.setAlphaValue(opacity);
        self.clip
            .setAppearance(super::see_through::appearance_for(page).as_deref());
    }

    /// Opens the paper, `size` large, along `hole`, whose bounds are `bounds`. A hole
    /// already open morphs there inside an animation group, unless `cut_short`.
    fn open(&self, size: (f64, f64), hole: &CGPath, bounds: Rect, cut_short: bool) {
        self.clip.setFrame(ns_rect(bounds));
        self.clip.setHidden(false);
        let inner = Rect::new(0.0, 0.0, bounds.width, bounds.height);
        self.tint.setFrame(ns_rect(inner));
        if let Some(pane) = &self.pane {
            pane.setFrame(ns_rect(Rect::new(
                -PAST,
                -PAST,
                bounds.width + 2.0 * PAST,
                bounds.height + 2.0 * PAST,
            )));
        }
        let path = CGMutablePath::new();
        // SAFETY: null transforms are allowed and mean identity, and the path is ours.
        unsafe {
            CGMutablePath::add_rect(
                Some(&path),
                std::ptr::null(),
                ns_rect(Rect::new(0.0, 0.0, size.0, size.1)),
            );
            CGMutablePath::add_path(Some(&path), std::ptr::null(), Some(hole));
        }
        let context = NSAnimationContext::currentContext();
        if self.open.replace(!cut_short) && !cut_short && context.allowsImplicitAnimation() {
            Self::morph(&self.mask, &context);
            Self::morph(&self.rim_line, &context);
        }
        self.mask.setPath(Some(&path));
        self.paper.set_mask(Some(&self.mask));
        self.rim.setFrame(self.paper.bounds());
        self.rim_line.setPath(Some(hole));
        self.rim.setHidden(false);
    }

    /// Eases `line` from where it is over the time `context` animates in.
    fn morph(line: &CAShapeLayer, context: &NSAnimationContext) {
        let Some(from) = line.path() else { return };
        let anim = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str("path")));
        let from: &AnyObject =
            // SAFETY: Core Foundation types are toll-free usable as Objective-C
            // objects, and the borrow keeps the path alive.
            unsafe { &*std::ptr::from_ref::<CGPath>(&from).cast::<AnyObject>() };
        // SAFETY: a `CGPath` is the documented value for a path animation.
        unsafe { anim.setFromValue(Some(from)) };
        anim.setDuration(context.duration());
        anim.setTimingFunction(context.timingFunction().as_deref());
        line.addAnimation_forKey(&anim, Some(&NSString::from_str(MORPH_KEY)));
    }
}

impl State {
    /// True when `space`'s active tab is glass: the sidebar floats over the page, the
    /// tab sits in its row, and macOS is not asked for solid surfaces.
    pub(super) fn is_glass(&self, space: &Space) -> bool {
        self.sidebar.is_compact()
            && space.id() == self.browser.active_space().id()
            && self.has_hole(space)
            && !style::wants_solid()
    }

    /// True when `space`'s active tab is a hole: a row beside the page, not in the hand.
    pub(super) fn has_hole(&self, space: &Space) -> bool {
        !self.on_top()
            && space
                .active()
                .is_some_and(|t| !self.is_dragged(SidebarItem::Tab(t)))
    }

    fn is_dragged(&self, item: SidebarItem) -> bool {
        self.drag.is_some_and(|d| d.active && d.item == item)
    }

    /// True when `item`'s row lies in the hole, so it needs no fill of its own.
    pub(super) fn in_hole(&self, space: &Space, item: SidebarItem) -> bool {
        self.shows_page(space, item) && self.has_hole(space) && !self.is_dragged(item)
    }

    /// Colors the glass for the page its tab shows.
    pub(super) fn update_glass(&self) {
        let space = self.browser.active_space();
        let item = space.active().map(SidebarItem::Tab);
        self.ui
            .glass
            .set_seen(item.and_then(|item| self.seen_through(space, item)));
    }

    /// Opens the paper along `cut`, or closes it with no row to show. The floating sidebar's shadow breaks there too.
    pub(super) fn apply_hole(&self, space: &Space, cut: Option<layout::Cut>) {
        let ui = &self.ui;
        let size = ui.sidebar_host.bounds().size;
        let side = self.sidebar.side();
        let Some(cut) = cut else {
            ui.glass.close();
            ui.sidebar_host.set_shadow_notch(None);
            return;
        };
        let outline = cg_path(&layout::hole_path(cut.row, side, size.width), 1.0);
        // The list hides part of a row scrolled half out of it.
        let cut_short = !cut.whole;
        let shown = cut.window;
        let hole: CFRetained<CGPath> = if cut_short {
            // SAFETY: a null transform is allowed and means identity.
            let band = unsafe { CGPath::with_rect(ns_rect(shown), std::ptr::null()) };
            CGPath::new_copy_by_intersecting_path(Some(&outline), Some(&band), false)
                .unwrap_or(band)
        } else {
            CFRetained::from(&*outline as &CGPath)
        };
        ui.sidebar_host.set_shadow_notch(Some(hole.clone()));
        if self.is_glass(space) {
            ui.glass
                .open((size.width, size.height), &hole, shown, cut_short);
        } else {
            ui.glass.close();
        }
    }
}
