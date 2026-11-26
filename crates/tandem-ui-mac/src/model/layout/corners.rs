//! Geometry of the page's rounded corners.
//!
//! Web content is never clipped to a rounded shape. A layer that masks its
//! sublayers to a corner radius makes Core Animation draw the whole page off
//! screen and mask it on every frame, which costs frames while scrolling. Instead
//! the page is clipped to a plain rectangle, and a ring in the backdrop's color
//! covers its corners. The ring is a layer border: it sits just outside the page
//! along the edges and only reaches over the page at the corners.

use super::{CONTENT_RADIUS, Rect};

/// Width of the ring that rounds the page's corners. It must reach past the
/// page's corner, which takes a little under half the radius, so the full
/// radius leaves room for the continuous corner curve.
pub const CORNER_BAND: f64 = CONTENT_RADIUS;

/// The ring that rounds the page's corners, in the page card's own coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CornerRing {
    /// The ring's frame: the card's bounds grown by [`CORNER_BAND`] on every side.
    pub frame: Rect,
    /// Outer corner radius. Its inner edge then has the page's radius.
    pub radius: f64,
    /// Border width.
    pub width: f64,
}

/// The ring for a page card of `width` by `height` with corner `radius`.
/// With no radius the ring stays outside the card and covers nothing of it.
#[must_use]
pub fn corner_ring(width: f64, height: f64, radius: f64) -> CornerRing {
    let band = CORNER_BAND;
    CornerRing {
        frame: Rect::new(-band, -band, width + 2.0 * band, height + 2.0 * band),
        radius: radius.max(0.0) + band,
        width: band,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inner_edge_matches_the_card() {
        let ring = corner_ring(800.0, 600.0, CONTENT_RADIUS);
        // The inner edge sits on the card's bounds.
        assert_eq!(ring.frame.x + ring.width, 0.0);
        assert_eq!(ring.frame.y + ring.width, 0.0);
        assert_eq!(ring.frame.width - 2.0 * ring.width, 800.0);
        assert_eq!(ring.frame.height - 2.0 * ring.width, 600.0);
        // And is rounded like the card.
        assert_eq!(ring.radius - ring.width, CONTENT_RADIUS);
    }

    #[test]
    fn band_reaches_past_a_circular_corner() {
        // A circular corner of radius r leaves r * (sqrt 2 - 1) uncovered on the
        // diagonal. The ring's outer edge must lie beyond the card's corner there.
        let ring = corner_ring(800.0, 600.0, CONTENT_RADIUS);
        let outer_gap = ring.radius * (2f64.sqrt() - 1.0);
        let card_corner = ring.width * 2f64.sqrt();
        assert!(outer_gap < card_corner);
    }

    #[test]
    fn square_card_gets_a_square_inner_edge() {
        let ring = corner_ring(800.0, 600.0, 0.0);
        assert_eq!(ring.radius, ring.width);
        let ring = corner_ring(800.0, 600.0, -3.0);
        assert_eq!(ring.radius, ring.width);
    }
}
