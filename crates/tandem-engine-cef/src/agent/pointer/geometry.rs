//! Where to point at a node: the centre of its largest visible box.
//!
//! `DOM.getContentQuads` gives one quad per line box, eight numbers each, in CSS
//! pixels of the viewport. A node that wraps over lines has several. The point is the
//! centre of whichever quad shows the most area inside the viewport, so a link that
//! wraps is clicked on a part that is on screen. `DOM.getBoxModel` gives one content
//! quad in the same form, and is the fallback when there are no content quads.
//!
//! A frame in another process gives its quads in its own viewport. [`shift`] moves
//! them by the frame's offset in the page, so they line up with the page's input.

/// A point in CSS pixels of the viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Point {
    /// Distance from the left edge.
    pub x: f64,
    /// Distance from the top edge.
    pub y: f64,
}

/// An axis-aligned rectangle in CSS pixels of the viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width, never negative.
    pub width: f64,
    /// Height, never negative.
    pub height: f64,
}

/// A box smaller than this on either side cannot be pointed at.
const MIN_SIDE: f64 = 0.5;

impl Point {
    /// The viewport's top left corner.
    pub(crate) const ORIGIN: Point = Point { x: 0.0, y: 0.0 };

    /// This point moved by `by`.
    pub(crate) fn plus(self, by: Point) -> Point {
        Point {
            x: self.x + by.x,
            y: self.y + by.y,
        }
    }

    /// This point moved back by `by`.
    pub(crate) fn minus(self, by: Point) -> Point {
        Point {
            x: self.x - by.x,
            y: self.y - by.y,
        }
    }

    /// The point a fraction of the way from `self` to `to`.
    pub(crate) fn lerp(self, to: Point, t: f64) -> Point {
        Point {
            x: self.x + (to.x - self.x) * t,
            y: self.y + (to.y - self.y) * t,
        }
    }
}

impl Rect {
    /// The bounding box of a DevTools quad: four corners as `x1, y1, ... x4, y4`.
    /// Returns `None` unless there are exactly eight finite numbers.
    pub(crate) fn from_quad(quad: &[f64]) -> Option<Rect> {
        if quad.len() != 8 || quad.iter().any(|v| !v.is_finite()) {
            return None;
        }
        let xs = [quad[0], quad[2], quad[4], quad[6]];
        let ys = [quad[1], quad[3], quad[5], quad[7]];
        let (left, right) = min_max(xs);
        let (top, bottom) = min_max(ys);
        Some(Rect {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        })
    }

    /// The overlap of two rectangles, or `None` when they do not overlap.
    pub(crate) fn intersect(self, other: Rect) -> Option<Rect> {
        let left = self.x.max(other.x);
        let top = self.y.max(other.y);
        let right = (self.x + self.width).min(other.x + other.width);
        let bottom = (self.y + self.height).min(other.y + other.height);
        if right - left < MIN_SIDE || bottom - top < MIN_SIDE {
            return None;
        }
        Some(Rect {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        })
    }

    /// Width times height.
    pub(crate) fn area(self) -> f64 {
        self.width * self.height
    }

    /// The centre point.
    pub(crate) fn centre(self) -> Point {
        Point {
            x: self.x + self.width / 2.0,
            y: self.y + self.height / 2.0,
        }
    }
}

/// The point to aim at for a node with these quads in a viewport of this size.
///
/// Returns `None` when no quad shows inside the viewport. The caller scrolls the node
/// into view first, so `None` after that means the node has no visible box.
pub(crate) fn target_point(quads: &[Vec<f64>], viewport: Rect) -> Option<Point> {
    quads
        .iter()
        .filter_map(|q| Rect::from_quad(q))
        .filter_map(|r| r.intersect(viewport))
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .map(Rect::centre)
}

/// A quad moved by `by`: each `x` by `by.x`, each `y` by `by.y`.
pub(crate) fn shift(quad: &[f64], by: Point) -> Vec<f64> {
    quad.iter()
        .enumerate()
        .map(|(i, v)| if i % 2 == 0 { v + by.x } else { v + by.y })
        .collect()
}

fn min_max(values: [f64; 4]) -> (f64, f64) {
    values
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
            (lo.min(v), hi.max(v))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEWPORT: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };

    fn quad(x: f64, y: f64, w: f64, h: f64) -> Vec<f64> {
        vec![x, y, x + w, y, x + w, y + h, x, y + h]
    }

    #[test]
    fn quads_from_a_frame_move_by_its_offset() {
        let by = Point { x: 20.0, y: 140.0 };
        assert_eq!(
            shift(&quad(5.0, 10.0, 30.0, 20.0), by),
            quad(25.0, 150.0, 30.0, 20.0)
        );
        let p = Point { x: 40.0, y: 160.0 };
        assert_eq!(p.minus(by).plus(by), p);
        assert_eq!(Point::ORIGIN.plus(by), by);
    }

    #[test]
    fn centre_of_a_single_box() {
        let p = target_point(&[quad(100.0, 50.0, 80.0, 20.0)], VIEWPORT);
        assert_eq!(p, Some(Point { x: 140.0, y: 60.0 }));
    }

    #[test]
    fn a_wrapped_link_uses_its_largest_line() {
        let quads = [quad(700.0, 10.0, 100.0, 20.0), quad(0.0, 30.0, 300.0, 20.0)];
        let p = target_point(&quads, VIEWPORT);
        assert_eq!(p, Some(Point { x: 150.0, y: 40.0 }));
    }

    #[test]
    fn a_box_half_off_screen_is_clicked_on_its_visible_half() {
        let p = target_point(&[quad(-100.0, 0.0, 200.0, 40.0)], VIEWPORT);
        assert_eq!(p, Some(Point { x: 50.0, y: 20.0 }));
    }

    #[test]
    fn off_screen_empty_and_malformed_boxes_give_no_point() {
        assert_eq!(
            target_point(&[quad(900.0, 0.0, 50.0, 50.0)], VIEWPORT),
            None
        );
        assert_eq!(target_point(&[quad(10.0, 10.0, 0.0, 0.0)], VIEWPORT), None);
        assert_eq!(target_point(&[vec![1.0, 2.0, 3.0]], VIEWPORT), None);
        assert_eq!(target_point(&[vec![f64::NAN; 8]], VIEWPORT), None);
        assert_eq!(target_point(&[], VIEWPORT), None);
    }

    #[test]
    fn a_rotated_quad_uses_its_bounding_box() {
        let diamond = vec![50.0, 0.0, 100.0, 50.0, 50.0, 100.0, 0.0, 50.0];
        let p = target_point(&[diamond], VIEWPORT);
        assert_eq!(p, Some(Point { x: 50.0, y: 50.0 }));
    }

    #[test]
    fn lerp_walks_between_points() {
        let a = Point { x: 0.0, y: 0.0 };
        let b = Point { x: 10.0, y: -20.0 };
        assert_eq!(a.lerp(b, 0.5), Point { x: 5.0, y: -10.0 });
        assert_eq!(a.lerp(b, 1.0), b);
    }
}
