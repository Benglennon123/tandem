//! Frames for the human's replay, as plain data: what to capture after a step, and
//! where to mark the node it acted on. See ADR 0034.
//!
//! A frame is the viewport, as JPEG, at most [`FRAME_WIDTH`] pixels wide. It is
//! never handed to an agent.

use tandem_core::trail::{Mark, MarkShape};

use super::capture::{self, Capture, Layout, Region};
use super::pointer::geometry::Rect;

/// The widest a frame gets, in image pixels.
pub(crate) const FRAME_WIDTH: f64 = 1280.0;

/// JPEG quality of a frame. A little above the agent's screenshots, since a human
/// watches it.
pub(crate) const FRAME_QUALITY: u8 = 70;

/// The side of a ring's square, in CSS pixels, around where a click landed.
pub(crate) const RING: f64 = 40.0;

/// Plans the capture of the viewport for a frame.
pub(crate) fn plan(layout: Layout) -> Result<Capture, String> {
    let mut capture = capture::plan_within(Region::Viewport, layout, FRAME_WIDTH)?;
    capture.quality = FRAME_QUALITY;
    Ok(capture)
}

/// The mark for a node whose border box is `target`, in viewport CSS pixels, on the
/// image `capture` makes. A ring sits on the box's centre. `None` when the node is
/// out of view.
pub(crate) fn mark(shape: MarkShape, target: Rect, capture: &Capture) -> Option<Mark> {
    let area = match shape {
        MarkShape::Box => target,
        MarkShape::Ring => {
            let c = target.centre();
            Rect {
                x: c.x - RING / 2.0,
                y: c.y - RING / 2.0,
                width: RING,
                height: RING,
            }
        }
    };
    let map = capture.map;
    let (w, h) = (f64::from(capture.size.0), f64::from(capture.size.1));
    let to_px = |x: f64, y: f64| {
        (
            (x - map.left) / map.css_per_px,
            (y - map.top) / map.css_per_px,
        )
    };
    let (left, top) = to_px(area.x, area.y);
    let (right, bottom) = to_px(area.x + area.width, area.y + area.height);
    // A ring keeps its shape at an edge. A box is cut to the image.
    if shape == MarkShape::Ring {
        let centre = to_px(target.centre().x, target.centre().y);
        let inside = (0.0..=w).contains(&centre.0) && (0.0..=h).contains(&centre.1);
        return inside.then_some(Mark {
            shape,
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        });
    }
    let (x, y) = (left.max(0.0), top.max(0.0));
    let (r, b) = (right.min(w), bottom.min(h));
    (r - x >= 1.0 && b - y >= 1.0).then_some(Mark {
        shape,
        x,
        y,
        width: r - x,
        height: b - y,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::capture::Area;

    fn layout(width: f64) -> Layout {
        Layout {
            viewport: Area {
                x: 0.0,
                y: 500.0,
                width,
                height: 800.0,
            },
            content_width: width,
            content_height: 4000.0,
            device_scale: 2.0,
        }
    }

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_frame_is_the_viewport_at_most_1280_wide() {
        let small = plan(layout(1000.0)).unwrap();
        assert_eq!(small.size, (1000, 800));
        assert!(!small.beyond_viewport);
        assert_eq!(small.quality, FRAME_QUALITY);
        let wide = plan(layout(2560.0)).unwrap();
        assert_eq!(wide.size, (1280, 400));
        // Half size, on a 2x display: a quarter of the device pixels.
        assert!((wide.scale - 0.25).abs() < 1e-9);
    }

    #[test]
    fn a_box_scales_with_the_frame_and_is_cut_to_it() {
        let wide = plan(layout(2560.0)).unwrap();
        let mark = mark(MarkShape::Box, rect(200.0, 100.0, 400.0, 60.0), &wide).unwrap();
        assert_eq!(
            (mark.x, mark.y, mark.width, mark.height),
            (100.0, 50.0, 200.0, 30.0)
        );
        let cut = super::mark(MarkShape::Box, rect(2500.0, 700.0, 200.0, 200.0), &wide).unwrap();
        assert_eq!(
            (cut.x, cut.y, cut.width, cut.height),
            (1250.0, 350.0, 30.0, 50.0)
        );
        assert!(super::mark(MarkShape::Box, rect(0.0, 900.0, 50.0, 50.0), &wide).is_none());
    }

    #[test]
    fn a_ring_centres_on_the_target_and_keeps_its_size() {
        let small = plan(layout(1000.0)).unwrap();
        let ring = mark(MarkShape::Ring, rect(0.0, 0.0, 20.0, 10.0), &small).unwrap();
        assert_eq!(
            (ring.x, ring.y, ring.width, ring.height),
            (-10.0, -15.0, RING, RING)
        );
        assert!(mark(MarkShape::Ring, rect(0.0, -100.0, 20.0, 10.0), &small).is_none());
    }
}
