//! Where a tab's page goes while DevTools are docked. Docked DevTools fill the
//! tab's view and say where the page sits: beside their own panels, or inside the
//! device toolbar's frame. Plain data.

/// A rectangle in a non-flipped view: the origin is the bottom left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// Left edge.
    pub x: f64,
    /// Bottom edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// The smallest the DevTools window gets, in points.
pub const MIN_WINDOW: f64 = 240.0;

/// The page's frame in a tab view of `width` by `height` points, from bounds DevTools
/// measure from the view's top left. Kept inside the view.
#[must_use]
pub fn page_frame(bounds: Frame, width: f64, height: f64) -> Frame {
    let x = bounds.x.clamp(0.0, width.max(0.0));
    let top = bounds.y.clamp(0.0, height.max(0.0));
    let w = bounds.width.max(0.0).min(width - x);
    let h = bounds.height.max(0.0).min(height - top);
    Frame {
        x,
        y: height - top - h,
        width: w.max(0.0),
        height: h.max(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(x: f64, y: f64, width: f64, height: f64) -> Frame {
        Frame {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn docked_right_leaves_the_page_on_the_left() {
        // DevTools on the right: the page takes the left 700 of 1200.
        let f = page_frame(frame(0.0, 0.0, 700.0, 800.0), 1200.0, 800.0);
        assert_eq!(f, frame(0.0, 0.0, 700.0, 800.0));
    }

    #[test]
    fn top_left_bounds_flip_to_the_bottom_left() {
        // The device frame: 393 by 600, 40 down from the top, centred across.
        let f = page_frame(frame(400.0, 40.0, 393.0, 600.0), 1200.0, 800.0);
        assert_eq!(f, frame(400.0, 160.0, 393.0, 600.0));
    }

    #[test]
    fn bounds_stay_inside_the_view() {
        let f = page_frame(frame(-10.0, -5.0, 5000.0, 5000.0), 1200.0, 800.0);
        assert_eq!(f, frame(0.0, 0.0, 1200.0, 800.0));
        let gone = page_frame(frame(2000.0, 900.0, 10.0, 10.0), 1200.0, 800.0);
        assert_eq!((gone.width, gone.height), (0.0, 0.0));
    }
}
