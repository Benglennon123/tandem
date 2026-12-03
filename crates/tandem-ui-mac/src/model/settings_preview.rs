//! Where the parts of a settings preview sit: a row of tiles, each showing a
//! small drawing of the browser window with one option applied.
//!
//! Every option that changes how tandem looks is picked from a tile that shows
//! it, not from a menu of names. All rectangles use a top-left origin with y
//! growing down.

use crate::model::layout::Rect;
use crate::model::sidebar::SidebarSide;
use crate::tokens::space;

/// `preview-gap`: the space between tiles.
pub const GAP: f64 = space::S12;
/// Space between a tile's drawing and its name.
pub const NAME_GAP: f64 = space::S8;
/// How tall a drawing is for its width, like a browser window.
const ASPECT: f64 = 0.62;

/// The drawings in a row of `count` tiles across `width`. Rows of up to three
/// share one tile size, so the theme and sidebar rows line up.
#[must_use]
pub fn tiles(count: usize, width: f64) -> Vec<Rect> {
    let per_row = count.max(3);
    // At most a handful of tiles, so the casts are exact.
    #[allow(clippy::cast_precision_loss)]
    let tile = ((width - GAP * (per_row as f64 - 1.0)) / per_row as f64)
        .floor()
        .max(0.0);
    let height = (tile * ASPECT).round();
    (0..count)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let x = i as f64 * (tile + GAP);
            Rect::new(x, 0.0, tile, height)
        })
        .collect()
}

/// The cells of an Essentials grid `columns` by `rows`, square, centred in a
/// drawing `width` by `height`.
#[must_use]
pub fn grid_cells(columns: usize, rows: usize, width: f64, height: f64) -> Vec<Rect> {
    let gap = (width * 0.04).round().max(2.0);
    let pad = (height * 0.14).round();
    // A grid is a few cells, so the casts are exact.
    #[allow(clippy::cast_precision_loss)]
    let (cols, rws) = (columns.max(1) as f64, rows.max(1) as f64);
    let across = (width - 2.0 * pad - (cols - 1.0) * gap) / cols;
    let down = (height - 2.0 * pad - (rws - 1.0) * gap) / rws;
    let cell = across.min(down).floor().max(0.0);
    let x0 = ((width - cols * cell - (cols - 1.0) * gap) / 2.0).round();
    let y0 = ((height - rws * cell - (rws - 1.0) * gap) / 2.0).round();
    (0..columns * rows)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let (c, r) = ((i % columns) as f64, (i / columns) as f64);
            Rect::new(x0 + c * (cell + gap), y0 + r * (cell + gap), cell, cell)
        })
        .collect()
}

/// The parts of a small browser window drawn `width` by `height`.
#[derive(Debug, Clone, PartialEq)]
pub struct MiniWindow {
    /// The three traffic lights.
    pub lights: [Rect; 3],
    /// The sidebar.
    pub sidebar: Rect,
    /// The address bar at the top of the sidebar.
    pub address: Rect,
    /// Three tab rows under it.
    pub rows: [Rect; 3],
    /// The page sheet.
    pub sheet: Rect,
    /// Two lines of text on the page.
    pub lines: [Rect; 2],
}

impl MiniWindow {
    /// Lays out a window with its sidebar on `side`.
    #[must_use]
    pub fn new(width: f64, height: f64, side: SidebarSide) -> Self {
        if side.is_top() {
            return Self::strip(width, height);
        }
        let pad = (width * 0.03).round().max(2.0);
        let bar = (width * 0.3).round();
        let sidebar_x = match side {
            SidebarSide::Right => width - bar,
            SidebarSide::Left | SidebarSide::Top => 0.0,
        };
        let sidebar = Rect::new(sidebar_x, 0.0, bar, height);
        let dot = (height * 0.06).round().max(3.0);
        let lights_top = (height * 0.1).round();
        // The lights ride the sidebar on the left, and sit over the page on the right.
        let lights =
            [0.0, 1.0, 2.0].map(|i| Rect::new(pad + i * (dot + 2.0), lights_top, dot, dot));
        let inner = bar - 2.0 * pad;
        let line = (height * 0.08).round().max(3.0);
        let address = Rect::new(sidebar_x + pad, lights_top + dot + pad, inner, line);
        let rows = [0.0, 1.0, 2.0].map(|i| {
            Rect::new(
                sidebar_x + pad,
                address.max_y() + pad + i * (line + pad),
                inner,
                line,
            )
        });
        let sheet_top = match side {
            SidebarSide::Right => address.y,
            SidebarSide::Left | SidebarSide::Top => pad,
        };
        let sheet_x = match side {
            SidebarSide::Right => pad,
            SidebarSide::Left | SidebarSide::Top => bar,
        };
        let sheet = Rect::new(
            sheet_x,
            sheet_top,
            (width - bar - pad).max(0.0),
            (height - sheet_top - pad).max(0.0),
        );
        let text_x = sheet.x + 2.0 * pad;
        let text_w = (sheet.width - 4.0 * pad).max(0.0);
        let lines = [
            Rect::new(text_x, sheet.y + 2.0 * pad, (text_w * 0.6).round(), line),
            Rect::new(text_x, sheet.y + 3.0 * pad + line, text_w, line),
        ];
        Self {
            lights,
            sidebar,
            address,
            rows,
            sheet,
            lines,
        }
    }

    /// The tab strip across the top: lights and three tabs in a row, the
    /// address bar under them, and the sheet below.
    fn strip(width: f64, height: f64) -> Self {
        let pad = (width * 0.03).round().max(2.0);
        let dot = (height * 0.06).round().max(3.0);
        let line = (height * 0.08).round().max(3.0);
        let lights_top = (height * 0.1).round();
        let lights =
            [0.0, 1.0, 2.0].map(|i| Rect::new(pad + i * (dot + 2.0), lights_top, dot, dot));
        let tab_x = lights[2].max_x() + 2.0 * pad;
        let tab_w = (width * 0.2).round();
        let tab_y = lights_top + (dot - line) / 2.0;
        let rows =
            [0.0, 1.0, 2.0].map(|i| Rect::new(tab_x + i * (tab_w + 2.0), tab_y, tab_w, line));
        let address = Rect::new(
            pad,
            rows[0].max_y() + pad,
            (width - 2.0 * pad).max(0.0),
            line,
        );
        let bar = address.max_y() + pad;
        let sheet = Rect::new(
            pad,
            bar,
            (width - 2.0 * pad).max(0.0),
            (height - bar - pad).max(0.0),
        );
        let text_x = sheet.x + 2.0 * pad;
        let text_w = (sheet.width - 4.0 * pad).max(0.0);
        let lines = [
            Rect::new(text_x, sheet.y + 2.0 * pad, (text_w * 0.6).round(), line),
            Rect::new(text_x, sheet.y + 3.0 * pad + line, text_w, line),
        ];
        Self {
            lights,
            sidebar: Rect::new(0.0, 0.0, width, bar),
            address,
            rows,
            sheet,
            lines,
        }
    }
}

#[cfg(test)]
mod tests {
    use tandem_settings::Choice;

    use super::*;

    fn inside(inner: Rect, outer: Rect) -> bool {
        inner.x >= outer.x
            && inner.y >= outer.y
            && inner.max_x() <= outer.max_x() + 1e-9
            && inner.max_y() <= outer.max_y() + 1e-9
    }

    #[test]
    fn tiles_fit_the_width_and_short_rows_share_a_size() {
        let three = tiles(3, 496.0);
        let two = tiles(2, 496.0);
        assert_eq!(two.len(), 2);
        assert_eq!(three[0], two[0]);
        assert!(three[2].max_x() <= 496.0);
        let five = tiles(5, 496.0);
        assert!(five[4].max_x() <= 496.0);
        assert!(five[0].width < three[0].width);
        for pair in five.windows(2) {
            assert!((pair[1].x - pair[0].max_x() - GAP).abs() < 1e-9);
        }
    }

    #[test]
    fn grid_cells_are_square_and_fit() {
        let (w, h) = (154.0, 96.0);
        let window = Rect::new(0.0, 0.0, w, h);
        for (cols, rows) in [(4, 2), (3, 3)] {
            let cells = grid_cells(cols, rows, w, h);
            assert_eq!(cells.len(), cols * rows);
            for c in &cells {
                assert!(inside(*c, window), "{cols}x{rows} {c:?}");
                assert!((c.width - c.height).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn the_sidebar_and_page_swap_sides() {
        let (w, h) = (154.0, 96.0);
        let window = Rect::new(0.0, 0.0, w, h);
        for side in SidebarSide::ALL.iter().copied() {
            let m = MiniWindow::new(w, h, side);
            for part in [m.sidebar, m.address, m.sheet, m.lines[0], m.lines[1]] {
                assert!(inside(part, window), "{side:?} {part:?}");
            }
            for row in m.rows {
                assert!(inside(row, m.sidebar), "{side:?} {row:?}");
            }
            for line in m.lines {
                assert!(inside(line, m.sheet), "{side:?} {line:?}");
            }
            // The page never runs under the sidebar.
            assert!(
                m.sheet.max_x() <= m.sidebar.x + 1e-9
                    || m.sheet.x >= m.sidebar.max_x() - 1e-9
                    || m.sheet.y >= m.sidebar.max_y() - 1e-9
            );
        }
        // On top the tabs run in a row beside the lights, with the sheet under them.
        let top = MiniWindow::new(w, h, SidebarSide::Top);
        assert!(top.rows[0].x > top.lights[2].max_x());
        assert!((top.rows[0].y - top.rows[2].y).abs() < 1e-9);
        assert!(top.rows[2].max_x() <= w);
        assert!(top.sheet.y >= top.address.max_y());
        let left = MiniWindow::new(w, h, SidebarSide::Left);
        let right = MiniWindow::new(w, h, SidebarSide::Right);
        assert!(left.sidebar.x < left.sheet.x);
        assert!(right.sidebar.x > right.sheet.x);
        // On the right the lights sit over the page, above the sheet.
        assert!(right.lights[2].max_y() <= right.sheet.y);
    }
}
