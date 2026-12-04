//! Geometry of the Essentials grid: square tiles in a 4 by 2 or 3 by 3 grid.
//! Tiles stretch to fill the sidebar's width. Only rows that hold a tile are
//! drawn, with their empty slots, so a few tiles take a single row.

use super::{Rect, SIDEBAR_PAD};
use crate::model::browser::EssentialsShape;
use crate::tokens::space;

/// Size of the favicon in a tile, `essential-icon` in the brand guide.
pub const ESSENTIAL_ICON: f64 = 20.0;
/// Gap between tiles, across and down.
pub const ESSENTIAL_GAP: f64 = space::S8;
/// Size of the return marker in a tile's corner.
pub const TILE_MARKER: f64 = space::S16;

/// Where the tiles go.
#[derive(Debug, Clone, PartialEq)]
pub struct EssentialsGrid {
    /// Tiles per row.
    pub columns: usize,
    /// Each tile's frame, in grid order.
    pub tiles: Vec<Rect>,
    /// Every slot of the rows that hold a tile, tiles first, then the empty ones.
    pub slots: Vec<Rect>,
    /// The rectangle the tiles fill.
    pub area: Rect,
}

impl EssentialsGrid {
    /// Lays out `count` tiles in `shape` for a sidebar `width` points wide, from
    /// `top` down, one row at a time. Tiles past the shape's capacity get no slot.
    #[must_use]
    pub fn new(count: usize, shape: EssentialsShape, width: f64, top: f64) -> Self {
        let inner = (width - 2.0 * SIDEBAR_PAD).max(0.0);
        let columns = shape.columns();
        #[allow(clippy::cast_precision_loss)]
        let cols = columns as f64;
        let tile = ((inner - (cols - 1.0) * ESSENTIAL_GAP) / cols).floor();
        let pitch = tile + ESSENTIAL_GAP;
        let rows = count.clamp(1, shape.capacity()).div_ceil(columns);
        let slots: Vec<Rect> = (0..rows * columns)
            .map(|i| {
                #[allow(clippy::cast_precision_loss)]
                let (col, row) = ((i % columns) as f64, (i / columns) as f64);
                Rect::new(SIDEBAR_PAD + col * pitch, top + row * pitch, tile, tile)
            })
            .collect();
        let tiles = slots[..count.min(slots.len())].to_vec();
        let bottom = slots.last().map_or(top, Rect::max_y);
        Self {
            columns,
            tiles,
            slots,
            area: Rect::new(SIDEBAR_PAD, top, inner, bottom - top),
        }
    }

    /// True when a point is close enough to the grid to drop a tab into it.
    #[must_use]
    pub fn takes_drop(&self, x: f64, y: f64) -> bool {
        let reach = ESSENTIAL_GAP;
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
        let pitch = first.width + ESSENTIAL_GAP;
        let rows = self.tiles.len().div_ceil(self.columns);
        let row = ((y - self.area.y + ESSENTIAL_GAP / 2.0) / pitch).floor();
        let col = ((x - self.area.x - first.width / 2.0) / pitch).floor() + 1.0;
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
            Some(before) => before.max_x() + ESSENTIAL_GAP / 2.0,
            None => first.x - ESSENTIAL_GAP / 2.0,
        };
        let row = index
            .checked_sub(1)
            .and_then(|i| self.tiles.get(i))
            .unwrap_or(first);
        Rect::new((x - thickness / 2.0).round(), row.y, thickness, row.height)
    }
}

/// Where the return marker sits in a tile: its top right corner.
#[must_use]
pub fn tile_marker(tile: Rect) -> Rect {
    let inset = space::S4 / 2.0;
    Rect::new(
        tile.max_x() - TILE_MARKER - inset,
        tile.y + inset,
        TILE_MARKER,
        TILE_MARKER,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::sidebar::{DEFAULT_WIDTH, MAX_WIDTH, MIN_WIDTH};

    #[test]
    fn the_grid_takes_only_the_rows_it_needs() {
        let g = EssentialsGrid::new(2, EssentialsShape::FourByTwo, DEFAULT_WIDTH, 0.0);
        assert_eq!(g.slots.len(), 4, "one row, its empty slots included");
        assert!((g.area.max_y() - g.slots[3].max_y()).abs() < 1e-9);
        let g = EssentialsGrid::new(4, EssentialsShape::FourByTwo, DEFAULT_WIDTH, 0.0);
        assert_eq!(
            g.slots.len(),
            4,
            "a full row asks for no empty one under it"
        );
        let g = EssentialsGrid::new(4, EssentialsShape::ThreeByThree, DEFAULT_WIDTH, 0.0);
        assert_eq!(g.slots.len(), 6);
    }

    #[test]
    fn the_grid_wraps_and_keeps_to_its_shape() {
        let g = EssentialsGrid::new(6, EssentialsShape::FourByTwo, DEFAULT_WIDTH, 100.0);
        assert_eq!(g.columns, 4);
        assert_eq!(g.tiles.len(), 6);
        assert_eq!(g.slots.len(), 8);
        let t = g.tiles[0];
        assert!((t.width - t.height).abs() < 1e-9, "square");
        assert!(g.slots[3].max_x() <= DEFAULT_WIDTH - SIDEBAR_PAD + 1e-9);
        assert!(
            (DEFAULT_WIDTH - SIDEBAR_PAD - g.slots[3].max_x()) < 4.0,
            "fills the width"
        );
        assert!(
            (g.tiles[4].y - (t.max_y() + ESSENTIAL_GAP)).abs() < 1e-9,
            "wraps"
        );
        assert!(
            (g.area.max_y() - g.slots[7].max_y()).abs() < 1e-9,
            "two full rows"
        );

        let g = EssentialsGrid::new(9, EssentialsShape::ThreeByThree, DEFAULT_WIDTH, 0.0);
        assert_eq!(g.slots.len(), 9);
        assert!(
            (g.area.max_y() - g.slots[8].max_y()).abs() < 1e-9,
            "three full rows"
        );
        assert!(g.tiles[0].width > 60.0, "three across are bigger");
        for width in [MIN_WIDTH, MAX_WIDTH] {
            let g = EssentialsGrid::new(9, EssentialsShape::ThreeByThree, width, 0.0);
            assert!(g.slots[2].max_x() <= width - SIDEBAR_PAD + 1e-9);
            let g = EssentialsGrid::new(9, EssentialsShape::FourByTwo, width, 0.0);
            assert_eq!(g.tiles.len(), 8, "no tile past the shape");
            assert!(g.tiles[0].width > ESSENTIAL_ICON);
        }
    }

    #[test]
    fn drop_slots_follow_the_pointer() {
        let g = EssentialsGrid::new(6, EssentialsShape::FourByTwo, DEFAULT_WIDTH, 0.0);
        let t = &g.tiles;
        assert_eq!(g.insert_index(t[0].x, t[0].center().1), 0);
        assert_eq!(g.insert_index(t[0].max_x(), t[0].center().1), 1);
        assert_eq!(g.insert_index(t[3].max_x() + 30.0, t[3].center().1), 4);
        assert_eq!(g.insert_index(t[5].max_x(), t[5].center().1), 6);
        assert_eq!(g.insert_index(500.0, 500.0), 6, "clamped to the end");
        let line = g.line(1, 2.0);
        assert!(line.x > t[0].max_x() && line.max_x() < t[1].x);
        assert!(g.line(0, 2.0).max_x() <= t[0].x);
        assert!(g.takes_drop(t[2].x, t[2].y));
        assert!(!g.takes_drop(t[2].x, g.area.max_y() + 40.0));
    }

    #[test]
    fn marker_sits_in_the_corner() {
        let tile = Rect::new(10.0, 10.0, 50.0, 50.0);
        let m = tile_marker(tile);
        assert!(m.max_x() <= tile.max_x() && m.y >= tile.y);
        assert!(m.x > tile.center().0);
    }
}
