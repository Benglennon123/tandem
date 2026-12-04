//! How the Closed list unfolds and folds away. Opening slides it up out of the
//! Closed row while the tabs above give it room, over `layout` with ease out.
//! Folding slides it back down with ease in, then hides it. Reduce Motion fades
//! it in and out over `fast` instead, and nothing slides.

use std::rc::Rc;

use super::super::*;
use super::{ClosedPanelViews, UNFOLD_DURATION};

impl ClosedPanelViews {
    /// Frames the panel at `frame`, in sidebar coordinates. Opening slides the
    /// list up out of the Closed row while the tabs above give it room. Folding
    /// slides it back down into the row, then hides it. With Reduce Motion it
    /// fades in and out over `fast` instead, and nothing slides.
    pub(super) fn apply_frames(&self, frame: Rect) {
        self.frame.set(frame);
        let open = self.model.is_open();
        let was = self.shown.replace(open);
        match (was, open) {
            (false, true) => self.unfold(frame),
            (true, true) => {
                self.layout_inside(frame);
                self.root.setFrame(ns_rect(frame));
            }
            (true, false) => self.fold(frame),
            (false, false) => {
                if self.root.isHidden() {
                    animate(0.0, || self.root.setFrame(ns_rect(frame)));
                }
            }
        }
    }

    /// Shows the panel folded into the Closed row, laid out whole, then lets
    /// the render's animation grow it to `frame`.
    fn unfold(&self, frame: Rect) {
        let reduce = style::reduce_motion();
        animate(0.0, || {
            let start = if reduce {
                frame
            } else {
                Rect::new(frame.x, frame.max_y(), frame.width, 0.0)
            };
            self.root.setFrame(ns_rect(start));
            self.layout_inside(frame);
            self.root.setAlphaValue(if reduce { 0.0 } else { 1.0 });
            self.root.setHidden(false);
        });
        if reduce {
            animate(FADE_DURATION, || self.root.setAlphaValue(1.0));
        } else {
            self.root.setFrame(ns_rect(frame));
        }
    }

    /// Slides the panel down into the Closed row, at `frame`'s bottom, or fades
    /// it out, then hides it unless it opened again meanwhile.
    fn fold(&self, frame: Rect) {
        let root = self.root.clone();
        let shown = Rc::clone(&self.shown);
        let done = move || {
            if !shown.get() {
                root.setHidden(true);
                root.setAlphaValue(1.0);
            }
        };
        if style::reduce_motion() {
            animate_then(
                FADE_DURATION,
                Ease::In,
                || self.root.setAlphaValue(0.0),
                done,
            );
        } else {
            let end = Rect::new(frame.x, frame.max_y(), frame.width, 0.0);
            animate_then(
                UNFOLD_DURATION,
                Ease::In,
                || self.root.setFrame(ns_rect(end)),
                done,
            );
        }
    }

    /// The curve the render that moves the tab list should use, once.
    pub(super) fn take_ease(&self) -> Option<Ease> {
        self.ease.take()
    }
}
