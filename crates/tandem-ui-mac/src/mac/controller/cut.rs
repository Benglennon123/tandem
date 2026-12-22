//! The cut that carries the active tab into the page. The geometry is
//! `model::layout::cut`.

use std::cell::Cell;

use objc2_quartz_core::CAShapeLayer;

use super::*;
use crate::mac::path::cg_path;
use crate::model::Space;
use crate::tokens::Rgb;

/// One space's cut: a window, and the hole's shape in it, filled with the page's color.
pub(super) struct CutView {
    window: Retained<Surface>,
    shape: Retained<Surface>,
    mask: Retained<CAShapeLayer>,
    /// The row, side and sidebar width the mask is drawn for.
    drawn: Cell<Option<(Rect, SidebarSide, f64)>>,
}

impl CutView {
    /// A hidden cut in `parent`, behind the rows added after it.
    pub(super) fn new(mtm: MainThreadMarker, parent: &NSView) -> Self {
        let window = Surface::decoration(mtm, Fill::Clear, 0.0);
        window.set_clips(true);
        // A masked fill rather than a filled shape, so the color follows the
        // appearance as every surface's does.
        let shape = Surface::decoration(mtm, Fill::Sheet, 0.0);
        let mask = CAShapeLayer::new();
        shape.set_mask(Some(&mask));
        window.addSubview(&shape);
        window.setHidden(true);
        parent.addSubview(&window);
        Self {
            window,
            shape,
            mask,
            drawn: Cell::new(None),
        }
    }

    /// Fills the cut with the page's color, or the sheet while it is not known.
    pub(super) fn set_seen(&self, page: Option<Rgb>) {
        self.shape.set_fill(page.map_or(Fill::Sheet, Fill::Seen));
    }

    /// Frames the cut, or hides it for `None`.
    fn place(&self, cut: Option<layout::Cut>, side: SidebarSide) {
        self.window.setHidden(cut.is_none());
        let Some(cut) = cut else { return };
        let window = cut.window;
        self.window.setFrame(ns_rect(window));
        self.shape
            .setFrame(ns_rect(Rect::new(0.0, 0.0, window.width, window.height)));
        // In the window's own coordinates, so a moving row only moves the window.
        let row = cut.row.offset(0.0, -window.y);
        let key = Some((row, side, window.width));
        if self.drawn.replace(key) != key {
            let path = cg_path(&layout::hole_path(row, side, window.width), 1.0);
            self.mask.setPath(Some(&path));
        }
    }
}

impl State {
    /// Cuts `row`, the active one, into the page, or hides the cut with no row to
    /// join. The cut sits outside the list's clip, so the first row's slope shows,
    /// and is held to the list here for a row `in_list`.
    ///
    /// Over the page the active tab is glass, and the hole for it takes the cut's place.
    pub(super) fn apply_cut(
        &self,
        page: &PageViews,
        space: &Space,
        row: Option<Rect>,
        in_list: bool,
        width: f64,
    ) {
        let band = if in_list {
            let list = page.list.frame();
            (list.origin.y, list.origin.y + list.size.height)
        } else {
            (f64::NEG_INFINITY, f64::INFINITY)
        };
        let side = self.sidebar.side();
        let cut = row.and_then(|r| layout::cut(r, side, width, band));
        page.cut.place(cut.filter(|_| !self.is_glass(space)), side);
        if space.id() == self.browser.active_space().id() {
            self.apply_hole(space, cut);
        }
    }
}
