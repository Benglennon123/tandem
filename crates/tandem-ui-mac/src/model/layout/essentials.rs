//! Geometry of the Essentials grid: square tiles in rows of as many as fit.

use super::{Rect, SIDEBAR_PAD};
use crate::tokens::space;

/// Narrowest tile, `essential-min` in the brand guide. Tiles grow to fill the row.
pub const ESSENTIAL_MIN: f64 = 44.0;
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
    /// The rectangle the tiles fill.
    pub area: Rect,
}

/// Tiles that fit across a sidebar `width` points wide. Always at least one.
#[must_use]
pub fn columns(width: f64) -> usize {
    let inner = (width - 2.0 * SIDEBAR_PAD).max(0.0);
    let fit = ((inner + ESSENTIAL_GAP) / (ESSENTIAL_MIN + ESSENTIAL_GAP)).floor();
    // Bounded: a sidebar is a few hundred points wide.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let fit = fit.max(1.0) as usize;
    fit
}

impl EssentialsGrid {
    /// Lays out `count` tiles for a sidebar `width` points wide, from `top` down.
    #[must_use]
    pub fn new(count: usize, width: f64, top: f64) -> Self {
        let inner = (width - 2.0 * SIDEBAR_PAD).max(0.0);
        let columns = columns(width);
        #[allow(clippy::cast_precision_loss)]
        let cols = columns as f64;
        let tile = ((inner - (cols - 1.0) * ESSENTIAL_GAP) / cols).floor();
        let pitch = tile + ESSENTIAL_GAP;
        let tiles: Vec<Rect> = (0..count)
            .map(|i| {
                #[allow(clippy::cast_precision_loss)]
                let (col, row) = ((i % columns) as f64, (i / columns) as f64);
                Rect::new(SIDEBAR_PAD + col * pitch, top + row * pitch, tile, tile)
            })
            .collect();
        let bottom = tiles.last().map_or(top, Rect::max_y);
        Self {
            columns,
            tiles,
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
    fn four_square_tiles_fit_the_default_width() {
        assert_eq!(columns(DEFAULT_WIDTH), 4);
        assert!(columns(MIN_WIDTH) >= 3);
        assert!(columns(MAX_WIDTH) > 4);
        let g = EssentialsGrid::new(6, DEFAULT_WIDTH, 100.0);
        assert_eq!(g.tiles.len(), 6);
        let t = g.tiles[0];
        assert!((t.width - t.height).abs() < 1e-9, "square");
        assert!(t.width >= ESSENTIAL_MIN);
        assert!(g.tiles[3].max_x() <= DEFAULT_WIDTH - SIDEBAR_PAD + 1e-9);
        assert!(
            (g.tiles[4].y - (t.max_y() + ESSENTIAL_GAP)).abs() < 1e-9,
            "wraps"
        );
        assert!((g.area.max_y() - g.tiles[5].max_y()).abs() < 1e-9);
    }

    #[test]
    fn drop_slots_follow_the_pointer() {
        let g = EssentialsGrid::new(6, DEFAULT_WIDTH, 0.0);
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
