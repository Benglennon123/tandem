//! The cut that carries the active tab into the page.
//!
//! The active row is a hole in the paper. Near the page it widens into it on one
//! long S-curve above and below, `tab-slope`, as a paper folder's tab does. The
//! hole is one shape: the row and its two slopes.

use super::Rect;
use crate::model::agent_mark::PathStep;
use crate::model::sidebar::SidebarSide;
use crate::tokens::radius;
use crate::tokens::tab_slope::{LEAVE, MEET, RISE, RUN};

/// Where the active row's hole shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cut {
    /// The band of the sidebar it shows through, in the row's coordinates. It is cut
    /// short where the list cuts the row.
    pub window: Rect,
    /// The row it runs around.
    pub row: Rect,
    /// False where the list hides part of it.
    pub whole: bool,
}

/// The hole that joins `row` to the page, which starts at the inner edge of a sidebar
/// `width` wide on `side`. `band` is the top and bottom of the list the row
/// scrolls in. `None` for the strip across the top, which no tab leaves, and for
/// a row scrolled out of the list.
#[must_use]
pub fn cut(row: Rect, side: SidebarSide, width: f64, band: (f64, f64)) -> Option<Cut> {
    if side.is_top() || row.max_y() <= band.0 || row.y >= band.1 {
        return None;
    }
    // A slope shows past the list's edge, so the first row keeps its own, but not
    // where the list hides the row's edge it grows from.
    let (over, under) = (row.y < band.0, row.max_y() > band.1);
    let top = if over { band.0 } else { row.y - RISE };
    let bottom = if under { band.1 } else { row.max_y() + RISE };
    Some(Cut {
        window: Rect::new(0.0, top, width, bottom - top),
        row,
        whole: !over && !under,
    })
}

/// How far a curve's handles reach along a quarter circle, per point of radius.
const ROUND: f64 = 0.5523;

/// The outline of the whole hole: `row` and its two slopes as one shape, in the
/// coordinates of a sidebar `width` wide on `side`. It always has the same steps,
/// so one can morph into another.
#[must_use]
pub fn hole_path(row: Rect, side: SidebarSide, width: f64) -> [PathStep; 10] {
    // Across from the sidebar's outer edge, for either side.
    let x = |across: f64| match side {
        SidebarSide::Right => width - across,
        SidebarSide::Left | SidebarSide::Top => across,
    };
    let start = match side {
        SidebarSide::Right => width - row.max_x(),
        SidebarSide::Left | SidebarSide::Top => row.x,
    };
    let (top, foot) = (row.y, row.max_y());
    let (r, k) = (radius::ROW, radius::ROW * (1.0 - ROUND));
    [
        PathStep::Move(x(start + r), top),
        PathStep::Line(x(width - RUN), top),
        PathStep::Curve(
            x(width - LEAVE),
            top,
            x(width),
            top - MEET,
            x(width),
            top - RISE,
        ),
        PathStep::Line(x(width), foot + RISE),
        PathStep::Curve(
            x(width),
            foot + MEET,
            x(width - LEAVE),
            foot,
            x(width - RUN),
            foot,
        ),
        PathStep::Line(x(start + r), foot),
        PathStep::Curve(x(start + k), foot, x(start), foot - k, x(start), foot - r),
        PathStep::Line(x(start), top + r),
        PathStep::Curve(x(start), top + k, x(start + k), top, x(start + r), top),
        PathStep::Close,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: Rect = Rect {
        x: 8.0,
        y: 100.0,
        width: 224.0,
        height: 36.0,
    };
    const ALL: (f64, f64) = (0.0, 800.0);

    #[test]
    fn it_covers_the_row_and_its_slopes() {
        let c = cut(ROW, SidebarSide::Left, 240.0, ALL).unwrap();
        assert_eq!(
            c.window,
            Rect::new(0.0, ROW.y - RISE, 240.0, 36.0 + 2.0 * RISE)
        );
        assert!(c.whole);
        assert!(cut(ROW, SidebarSide::Top, 240.0, ALL).is_none());
    }

    #[test]
    fn the_list_cuts_it_with_the_row() {
        // Flush with the list's top, as the first tab: its slope still shows.
        let c = cut(ROW, SidebarSide::Left, 240.0, (100.0, 800.0)).unwrap();
        assert_eq!(c.window.y, ROW.y - RISE);
        assert!(c.whole);
        // Half under "New tab": it ends where the row does.
        let c = cut(ROW, SidebarSide::Left, 240.0, (110.0, 800.0)).unwrap();
        assert_eq!(c.window.y, 110.0);
        assert!(!c.whole);
        let c = cut(ROW, SidebarSide::Left, 240.0, (0.0, 120.0)).unwrap();
        assert_eq!(c.window.max_y(), 120.0);
        assert!(cut(ROW, SidebarSide::Left, 240.0, (136.0, 800.0)).is_none());
    }

    #[test]
    fn the_hole_runs_from_the_row_to_the_page() {
        let xs = |side, row| {
            hole_path(row, side, 240.0).map(|step| match step {
                PathStep::Move(x, _) | PathStep::Line(x, _) => x,
                PathStep::Curve(.., x, _) => x,
                PathStep::Close => 120.0,
            })
        };
        let left = xs(SidebarSide::Left, ROW);
        assert_eq!(left.iter().copied().fold(f64::MAX, f64::min), ROW.x);
        assert_eq!(left.iter().copied().fold(0.0, f64::max), 240.0);
        // On the right it is the same shape, mirrored.
        let right = xs(SidebarSide::Right, ROW);
        for (l, r) in left.iter().zip(&right) {
            assert_eq!(*l, 240.0 - r);
        }
    }

    #[test]
    fn it_stays_clear_of_the_next_row() {
        // Rows sit a step apart. By that height the slope has reached the room
        // between the rows and the page.
        let path = hole_path(ROW, SidebarSide::Left, 240.0);
        let [
            _,
            PathStep::Line(sx, sy),
            PathStep::Curve(ax, ay, bx, by, ex, ey),
            ..,
        ] = path
        else {
            panic!("no slope");
        };
        for i in 0..=100 {
            let t = f64::from(i) / 100.0;
            let u = 1.0 - t;
            let at = |p: f64, a: f64, b: f64, e: f64| {
                u * u * u * p + 3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t * e
            };
            let (x, y) = (at(sx, ax, bx, ex), at(sy, ay, by, ey));
            if ROW.y - y >= 4.0 {
                assert!(240.0 - x <= 8.0, "{x} at {y}");
            }
        }
    }
}
