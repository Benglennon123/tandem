//! Where comment mode sits over the page, in window points with y growing down.
//!
//! The pill is centred at the page's top, like the control pill. The list hangs under
//! it, centred on it, like the trail. The card sits under the element it is about,
//! lined up with its left edge, or above it when there is no room below, always
//! inside the page and clear of the pill and the list.

use tandem_core::comment::{Rect as CssRect, Size};

use crate::model::layout::Rect;
use crate::tokens::space;

/// The pill's height, the control pill's.
pub const PILL_HEIGHT: f64 = 32.0;

/// The list's width.
pub const LIST_WIDTH: f64 = 360.0;

/// The card's width.
pub const CARD_WIDTH: f64 = 296.0;

/// Between the element, or the pill, and what hangs off it.
const GAP: f64 = space::S8;

/// Inside the page's edges.
const INSET: f64 = space::S12;

/// The pill's frame inside `content`, `width` wide at most.
#[must_use]
pub fn pill(content: Rect, width: f64) -> Rect {
    let width = width.min(content.width - INSET * 2.0).max(0.0);
    Rect::new(
        content.x + (content.width - width) / 2.0,
        content.y + INSET,
        width,
        PILL_HEIGHT,
    )
}

/// The list's frame under `pill`, `height` tall at most, inside `content`.
#[must_use]
pub fn list(content: Rect, pill: Rect, height: f64) -> Rect {
    let width = LIST_WIDTH.min(content.width - INSET * 2.0).max(0.0);
    let top = pill.y + pill.height + GAP;
    let height = height
        .min(content.y + content.height - INSET - top)
        .max(0.0);
    let x = (pill.x + (pill.width - width) / 2.0)
        .clamp(content.x + INSET, content.x + content.width - INSET - width);
    Rect::new(x, top, width, height)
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

/// The card's frame, `height` tall, for an element at `at`, kept inside `content`
/// and below `pill`.
#[must_use]
pub fn card(content: Rect, at: Rect, pill: Rect, height: f64) -> Rect {
    let width = CARD_WIDTH.min(content.width - INSET * 2.0).max(0.0);
    let top = pill.y + pill.height + GAP;
    let bottom = content.y + content.height - INSET;
    let below = at.y + at.height + GAP;
    let y = if below + height <= bottom {
        below
    } else {
        at.y - GAP - height
    };
    let y = y.clamp(top, (bottom - height).max(top));
    let x = at.x.clamp(
        content.x + INSET,
        (content.x + content.width - INSET - width).max(content.x + INSET),
    );
    Rect::new(x, y, width, height)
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
    fn the_pill_is_centred_at_the_top_and_the_list_hangs_under_it() {
        let p = pill(PAGE, 400.0);
        assert_eq!(p, Rect::new(400.0, 62.0, 400.0, PILL_HEIGHT));
        let l = list(PAGE, p, 300.0);
        assert_eq!(l, Rect::new(420.0, 102.0, LIST_WIDTH, 300.0));
        assert!(list(PAGE, p, 5_000.0).height <= PAGE.height);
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
    fn the_card_goes_below_then_above_and_stays_clear_of_the_pill() {
        let p = pill(PAGE, 400.0);
        let at = Rect::new(200.0, 300.0, 80.0, 30.0);
        assert_eq!(
            card(PAGE, at, p, 120.0),
            Rect::new(200.0, 338.0, CARD_WIDTH, 120.0)
        );
        let low = Rect::new(200.0, 800.0, 80.0, 30.0);
        assert!((card(PAGE, low, p, 120.0).y - 672.0).abs() < f64::EPSILON);
        let high = Rect::new(200.0, 40.0, 80.0, 10.0);
        assert!(card(PAGE, high, p, 120.0).y >= p.y + p.height);
        let right = Rect::new(1090.0, 300.0, 5.0, 5.0);
        let c = card(PAGE, right, p, 120.0);
        assert!(c.x + c.width <= PAGE.x + PAGE.width - INSET);
    }
}
