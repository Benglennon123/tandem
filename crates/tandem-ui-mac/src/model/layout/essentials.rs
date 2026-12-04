//! Geometry of the Essentials grid: slim squircle tiles in rows that span the
//! sidebar's width edge to edge. The grid takes as few rows as it can, then
//! spreads its tiles evenly over them, so rows stay complete. Empty slots in
//! the last row are drawn, so the grid always reads as whole.

use super::{Rect, SIDEBAR_PAD};
use crate::model::MAX_ESSENTIALS;
use crate::tokens::space;

/// Largest favicon in a tile, `essential-icon` in the brand guide.
pub const ESSENTIAL_ICON: f64 = 20.0;
/// Gap between tiles in the strip, across.
pub const ESSENTIAL_GAP: f64 = space::S8;
/// Height of a tile in the sidebar, `essential-tile` in the brand guide.
pub(super) const ESSENTIAL_TILE_HEIGHT: f64 = 40.0;
/// Narrowest a tile gets before the grid takes another row.
pub(super) const ESSENTIAL_TILE_MIN_WIDTH: f64 = 48.0;
/// Gap between tiles in the sidebar, across and down.
pub(super) const GRID_GAP: f64 = 6.0;
/// Fewest slots in a row, so one or two tiles still read as a grid.
const MIN_COLUMNS: usize = 3;
/// Corner radius of a tile as a share of its shorter side, `tile-radius` in
/// the brand guide. With the continuous corner curve it draws a squircle.
pub(super) const TILE_RADIUS: f64 = 0.225;
/// Largest return marker in a tile's corner.
pub const TILE_MARKER: f64 = space::S16;
/// Least room between a tile's edge and its favicon.
const ICON_INSET: f64 = 5.0;

/// Where the tiles go.
#[derive(Debug, Clone, PartialEq)]
pub struct EssentialsGrid {
    /// Tiles per row.
    pub columns: usize,
    /// Gap between tiles, across and down.
    pub gap: f64,
    /// Each tile's frame, in grid order.
    pub tiles: Vec<Rect>,
    /// Every slot of the grid's rows, tiles first, then the empty ones.
    pub slots: Vec<Rect>,
    /// The rectangle the slots fill.
    pub area: Rect,
}

/// Columns and rows for `count` tiles in `inner` points: the fewest rows that
/// keep tiles at least their narrowest, with the tiles spread evenly over them.
#[must_use]
pub(super) fn grid_shape(count: usize, inner: f64) -> (usize, usize) {
    // A handful of columns, so the casts are exact.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let fit = ((inner + GRID_GAP) / (ESSENTIAL_TILE_MIN_WIDTH + GRID_GAP)).floor() as usize;
    let widest = fit.max(1);
    let count = count.clamp(1, MAX_ESSENTIALS);
    let rows = count.div_ceil(widest);
    let columns = count.div_ceil(rows).max(MIN_COLUMNS.min(widest));
    (columns, rows)
}

/// Corner radius of a tile, for a squircle.
#[must_use]
pub fn tile_radius(tile: Rect) -> f64 {
    (tile.width.min(tile.height) * TILE_RADIUS).round()
}

/// Size of the favicon in a tile: [`ESSENTIAL_ICON`], or smaller so it keeps
/// room around it in a small tile.
#[must_use]
pub fn tile_icon(tile: Rect) -> f64 {
    ESSENTIAL_ICON
        .min(tile.width.min(tile.height) - 2.0 * ICON_INSET)
        .max(0.0)
        .round()
}

impl EssentialsGrid {
    /// Lays out `count` tiles for a sidebar `width` points wide, from `top`
    /// down. Rows span the sidebar's inner width exactly. Tiles past
    /// [`MAX_ESSENTIALS`] get no slot.
    #[must_use]
    pub fn new(count: usize, width: f64, top: f64) -> Self {
        let inner = (width - 2.0 * SIDEBAR_PAD).max(0.0);
        let (columns, rows) = grid_shape(count, inner);
        let gap = GRID_GAP;
        #[allow(clippy::cast_precision_loss)]
        let cols = columns as f64;
        // Edges land on whole points and the last tile ends at the inner edge,
        // so widths differ by a point at most and nothing is left over.
        let edge = |i: f64| SIDEBAR_PAD + (i * (inner + gap) / cols).round();
        let pitch = ESSENTIAL_TILE_HEIGHT + gap;
        let slots: Vec<Rect> = (0..columns * rows)
            .map(|i| {
                #[allow(clippy::cast_precision_loss)]
                let (col, row) = ((i % columns) as f64, (i / columns) as f64);
                let x = edge(col);
                let w = edge(col + 1.0) - gap - x;
                Rect::new(x, top + row * pitch, w, ESSENTIAL_TILE_HEIGHT)
            })
            .collect();
        let tiles = slots[..count.min(slots.len())].to_vec();
        let bottom = slots.last().map_or(top, Rect::max_y);
        Self {
            columns,
            gap,
            tiles,
            slots,
            area: Rect::new(SIDEBAR_PAD, top, inner, bottom - top),
        }
    }

    /// True when a point is close enough to the grid to drop a tab into it.
    #[must_use]
    pub fn takes_drop(&self, x: f64, y: f64) -> bool {
        let reach = self.gap.max(ESSENTIAL_GAP);
        y >= self.area.y - reach
            && y < self.area.max_y() + reach
            && x >= self.area.x - reach
            && x < self.area.max_x() + reach
    }

    /// The slot a tab dropped at a point goes to: before the tile whose centre
    /// is right of the point, in the row under it.
    #[must_use]
    pub fn insert_index(&self, x: f64, y: f64) -> usize {
        let Some(first) = self.tiles.first() else {
            return 0;
        };
        let across = first.width + self.gap;
        let down = first.height + self.gap;
        let rows = self.tiles.len().div_ceil(self.columns);
        let row = ((y - self.area.y + self.gap / 2.0) / down).floor();
        let col = ((x - self.area.x - first.width / 2.0) / across).floor() + 1.0;
        #[allow(clippy::cast_precision_loss)]
        let row = row.clamp(0.0, rows.saturating_sub(1) as f64);
        #[allow(clippy::cast_precision_loss)]
        let col = col.clamp(0.0, self.columns as f64);
        // Both clamped to small non-negative counts above.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let index = row as usize * self.columns + col as usize;
        index.min(self.tiles.len())
    }

    /// The upright insertion line for slot `index`: right of the tile before it,
    /// or left of the first tile.
    #[must_use]
    pub fn line(&self, index: usize, thickness: f64) -> Rect {
        let Some(first) = self.tiles.first() else {
            return Rect::default();
        };
        let x = match index.checked_sub(1).and_then(|i| self.tiles.get(i)) {
            Some(before) => before.max_x() + self.gap / 2.0,
            None => first.x - self.gap / 2.0,
        };
        let row = index
            .checked_sub(1)
            .and_then(|i| self.tiles.get(i))
            .unwrap_or(first);
        Rect::new((x - thickness / 2.0).round(), row.y, thickness, row.height)
    }
}

/// Where the return marker sits in a tile: its top right corner. It shrinks
/// with a small tile, so it never covers the favicon.
#[must_use]
pub fn tile_marker(tile: Rect) -> Rect {
    let inset = space::S4 / 2.0;
    let side = TILE_MARKER.min((tile.width.min(tile.height) * 0.4).round());
    Rect::new(tile.max_x() - side - inset, tile.y + inset, side, side)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::sidebar::{DEFAULT_WIDTH, MAX_WIDTH, MIN_WIDTH};

    fn inner(width: f64) -> f64 {
        width - 2.0 * SIDEBAR_PAD
    }

    #[test]
    fn rows_are_few_and_even() {
        let w = inner(DEFAULT_WIDTH);
        assert_eq!(grid_shape(1, w), (3, 1), "one tile still reads as a grid");
        assert_eq!(grid_shape(3, w), (3, 1));
        assert_eq!(grid_shape(4, w), (4, 1));
        assert_eq!(grid_shape(5, w), (3, 2), "spread, not 4 and 1");
        assert_eq!(grid_shape(7, w), (4, 2));
        assert_eq!(grid_shape(9, w), (3, 3));
        assert_eq!(grid_shape(MAX_ESSENTIALS, w), (4, 4));
        assert_eq!(grid_shape(8, inner(MAX_WIDTH)), (4, 2));
        assert_eq!(
            grid_shape(7, inner(MAX_WIDTH)),
            (7, 1),
            "wide sidebar, one row"
        );
    }

    #[test]
    fn every_grid_spans_the_width_exactly() {
        for width in [MIN_WIDTH, DEFAULT_WIDTH, MAX_WIDTH] {
            for count in 1..=MAX_ESSENTIALS {
                let g = EssentialsGrid::new(count, width, 0.0);
                assert_eq!(g.tiles.len(), count);
                assert_eq!(g.slots.len() % g.columns, 0, "rows are complete");
                for row in g.slots.chunks(g.columns) {
                    assert!((row[0].x - SIDEBAR_PAD).abs() < 1e-9);
                    let end = row[row.len() - 1].max_x();
                    assert!((end - (width - SIDEBAR_PAD)).abs() < 1e-9, "edge to edge");
                    for pair in row.windows(2) {
                        assert!((pair[1].x - pair[0].max_x() - GRID_GAP).abs() < 1e-9);
                        assert!((pair[1].width - pair[0].width).abs() <= 1.0, "even");
                    }
                }
                for t in &g.slots {
                    assert!((t.height - ESSENTIAL_TILE_HEIGHT).abs() < 1e-9, "slim");
                    assert!(t.width >= ESSENTIAL_TILE_MIN_WIDTH - 1.0);
                    assert!(t.width.fract() == 0.0, "whole points");
                }
                let last = g.slots[g.slots.len() - 1];
                assert!((g.area.max_y() - last.max_y()).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn tiles_wrap_under_each_other() {
        let g = EssentialsGrid::new(6, DEFAULT_WIDTH, 100.0);
        assert_eq!(g.columns, 3);
        assert!((g.tiles[3].y - (g.tiles[0].max_y() + g.gap)).abs() < 1e-9);
        assert!((g.tiles[3].x - g.tiles[0].x).abs() < 1e-9);
    }

    #[test]
    fn corners_icons_and_markers_follow_the_tile() {
        let tile = Rect::new(0.0, 0.0, 70.0, ESSENTIAL_TILE_HEIGHT);
        assert!(
            (tile_radius(tile) - 9.0).abs() < 1e-9,
            "from the shorter side"
        );
        assert!((tile_icon(tile) - ESSENTIAL_ICON).abs() < 1e-9);
        let small = Rect::new(0.0, 0.0, 27.0, 27.0);
        assert!((tile_icon(small) - 17.0).abs() < 1e-9);
        assert!(tile_marker(small).width < TILE_MARKER);
        let m = tile_marker(tile);
        assert!(m.max_x() <= tile.max_x() && m.y >= tile.y);
        assert!(m.x > tile.center().0);
    }

    #[test]
    fn drop_slots_follow_the_pointer() {
        let g = EssentialsGrid::new(6, DEFAULT_WIDTH, 0.0);
        let t = &g.tiles;
        assert_eq!(g.insert_index(t[0].x, t[0].center().1), 0);
        assert_eq!(g.insert_index(t[0].max_x(), t[0].center().1), 1);
        assert_eq!(g.insert_index(t[2].max_x() + 30.0, t[2].center().1), 3);
        assert_eq!(g.insert_index(t[4].center().0, t[4].center().1), 4);
        assert_eq!(g.insert_index(t[5].max_x(), t[5].center().1), 6);
        assert_eq!(g.insert_index(500.0, 500.0), 6, "clamped to the end");
        let line = g.line(1, 2.0);
        assert!(line.x > t[0].max_x() && line.max_x() < t[1].x);
        assert!(g.line(0, 2.0).max_x() <= t[0].x);
        assert!(g.takes_drop(t[2].x, t[2].y));
        assert!(!g.takes_drop(t[2].x, g.area.max_y() + 40.0));
    }
}
