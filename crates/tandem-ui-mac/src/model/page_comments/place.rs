//! Where comment mode's cards sit over the page.
//!
//! The list is a card at the page's top right, like the find bar. The comment box
//! sits just under the element it is about, or above it when there is no room below,
//! and always inside the page, clear of the list.

use tandem_core::comment::{Rect as CssRect, Size};

use crate::model::layout::Rect;
use crate::tokens::space;

/// The list card's width.
pub const LIST_WIDTH: f64 = 340.0;

/// The comment box's width.
pub const BOX_WIDTH: f64 = 300.0;

/// The comment box's height: the element line, the field and the buttons.
pub const BOX_HEIGHT: f64 = 112.0;

/// Between the element and the box.
const GAP: f64 = space::S8;

/// The list's frame inside `content`, the page sheet, `height` tall at most.
#[must_use]
pub fn list(content: Rect, height: f64) -> Rect {
    let width = LIST_WIDTH.min(content.width - space::S24).max(0.0);
    let height = height.min(content.height - space::S24).max(0.0);
    Rect::new(
        content.x + content.width - width - space::S12,
        content.y + space::S12,
        width,
        height,
    )
}

/// The element's box in the window, from its box in the viewport. The page fills
/// `content`, so CSS pixels scale by the content's width over the viewport's.
#[must_use]
pub fn element(content: Rect, view: CssRect, viewport: Size) -> Rect {
    let scale = if viewport.width == 0 {
        1.0
    } else {
        content.width / f64::from(viewport.width)
    };
    Rect::new(
        content.x + view.x * scale,
        content.y + view.y * scale,
        view.width * scale,
        view.height * scale,
    )
}

/// The comment box's frame for an element at `at`, in window points, kept inside
/// `content` and off `list`. The window's y grows down.
#[must_use]
pub fn comment_box(content: Rect, at: Rect, list: Option<Rect>) -> Rect {
    let inset = space::S12;
    let width = BOX_WIDTH.min(content.width - inset * 2.0).max(0.0);
    let below = at.y + at.height + GAP;
    let fits_below = below + BOX_HEIGHT <= content.y + content.height - inset;
    let y = if fits_below {
        below
    } else {
        at.y - GAP - BOX_HEIGHT
    };
    let y = y.clamp(
        content.y + inset,
        (content.y + content.height - inset - BOX_HEIGHT).max(content.y + inset),
    );
    let mut x = at.x.clamp(
        content.x + inset,
        (content.x + content.width - inset - width).max(content.x + inset),
    );
    if let Some(l) = list {
        let overlaps = x + width > l.x && y < l.y + l.height && y + BOX_HEIGHT > l.y;
        if overlaps {
            x = (l.x - GAP - width).max(content.x + inset);
        }
    }
    Rect::new(x, y, width, BOX_HEIGHT)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: Rect = Rect {
        x: 100.0,
        y: 50.0,
        width: 1000.0,
        height: 800.0,
    };

    #[test]
    fn the_list_sits_top_right() {
        let l = list(PAGE, 400.0);
        assert_eq!(l, Rect::new(748.0, 62.0, 340.0, 400.0));
        assert!(list(PAGE, 5_000.0).height <= PAGE.height);
    }

    #[test]
    fn css_pixels_scale_to_the_page() {
        let at = element(
            PAGE,
            CssRect {
                x: 50.0,
                y: 100.0,
                width: 20.0,
                height: 10.0,
            },
            Size {
                width: 500,
                height: 400,
            },
        );
        assert_eq!(at, Rect::new(200.0, 250.0, 40.0, 20.0));
    }

    #[test]
    fn the_box_goes_below_then_above_and_stays_inside() {
        let at = Rect::new(200.0, 100.0, 80.0, 30.0);
        assert_eq!(
            comment_box(PAGE, at, None),
            Rect::new(200.0, 138.0, BOX_WIDTH, BOX_HEIGHT)
        );
        let low = Rect::new(200.0, 800.0, 80.0, 30.0);
        let b = comment_box(PAGE, low, None);
        assert!((b.y - (800.0 - GAP - BOX_HEIGHT)).abs() < f64::EPSILON);
        let right = Rect::new(1090.0, 100.0, 5.0, 5.0);
        let b = comment_box(PAGE, right, None);
        assert!(b.x + b.width <= PAGE.x + PAGE.width - space::S12);
    }

    #[test]
    fn the_box_steps_left_of_the_list() {
        let l = list(PAGE, 400.0);
        let at = Rect::new(900.0, 100.0, 40.0, 20.0);
        let b = comment_box(PAGE, at, Some(l));
        assert!(b.x + b.width <= l.x);
    }
}
