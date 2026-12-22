//! The welcome's Essentials grid: which suggestions are picked, within the room
//! the Essentials grid has left, and where the tiles sit.

use crate::model::MAX_ESSENTIALS;
use crate::model::layout::Rect;
use crate::tokens::space;

use super::suggest::PRESELECTED;

/// Tiles in a row of the picker.
pub const PICK_COLUMNS: usize = 4;
/// Height of a picker tile: the site icon over its name.
pub const PICK_TILE_HEIGHT: f64 = 76.0;
/// Gap between picker tiles, across and down. `preview-gap` in the brand guide.
pub const PICK_GAP: f64 = space::S12;
/// The site icon in a picker tile.
pub const PICK_ICON: f64 = 24.0;

/// Which suggestions are picked. At most as many as the Essentials grid has room
/// for, so nothing picked is dropped at the end.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EssentialPicks {
    picked: Vec<bool>,
    limit: usize,
}

impl EssentialPicks {
    /// Picks for `count` suggestions when the grid already holds `existing`
    /// Essentials. The first few start picked, until the grid has [`PRESELECTED`].
    #[must_use]
    pub fn new(count: usize, existing: usize) -> Self {
        let limit = MAX_ESSENTIALS.saturating_sub(existing);
        let start = PRESELECTED.saturating_sub(existing);
        Self {
            picked: (0..count).map(|i| i < start).collect(),
            limit,
        }
    }

    /// Picks as they stood, when the suggestions are looked up again.
    #[must_use]
    pub fn kept(picked: Vec<bool>, existing: usize) -> Self {
        Self {
            picked,
            limit: MAX_ESSENTIALS.saturating_sub(existing),
        }
    }

    /// Picks or unpicks suggestion `i`. Picking does nothing when the grid has no
    /// room left. Returns true when something changed.
    pub fn toggle(&mut self, i: usize) -> bool {
        let room = self.count() < self.limit;
        let Some(on) = self.picked.get_mut(i) else {
            return false;
        };
        if !*on && !room {
            return false;
        }
        *on = !*on;
        true
    }

    /// True when suggestion `i` is picked.
    #[must_use]
    pub fn is_picked(&self, i: usize) -> bool {
        self.picked.get(i).copied().unwrap_or(false)
    }

    /// True when suggestion `i` can be pressed: it is picked, or there is room.
    #[must_use]
    pub fn can_toggle(&self, i: usize) -> bool {
        self.is_picked(i) || (i < self.picked.len() && self.count() < self.limit)
    }

    /// How many are picked.
    #[must_use]
    pub fn count(&self) -> usize {
        self.picked.iter().filter(|p| **p).count()
    }

    /// The line under the grid: how many are picked out of the room left.
    #[must_use]
    pub fn caption(&self) -> String {
        if self.limit == 0 {
            return "Your Essentials are full. Remove one from its menu to make room.".to_owned();
        }
        format!(
            "{} of {} picked. Add more later from any tab's menu.",
            self.count(),
            self.limit
        )
    }
}

/// Frames of `count` picker tiles in a grid `width` points wide, from the top.
#[must_use]
pub fn pick_grid(count: usize, width: f64) -> Vec<Rect> {
    #[allow(clippy::cast_precision_loss)]
    let cols = PICK_COLUMNS as f64;
    let tile = ((width - (cols - 1.0) * PICK_GAP) / cols).floor();
    (0..count)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let (col, row) = ((i % PICK_COLUMNS) as f64, (i / PICK_COLUMNS) as f64);
            Rect::new(
                col * (tile + PICK_GAP),
                row * (PICK_TILE_HEIGHT + PICK_GAP),
                tile,
                PICK_TILE_HEIGHT,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_few_start_picked() {
        let picks = EssentialPicks::new(12, 0);
        assert_eq!(picks.count(), PRESELECTED);
        assert!(picks.is_picked(0) && !picks.is_picked(PRESELECTED));
    }

    #[test]
    fn picking_stops_at_the_grid_limit() {
        let mut picks = EssentialPicks::new(12, 0);
        for i in PRESELECTED..12 {
            picks.toggle(i);
        }
        assert_eq!(picks.count(), MAX_ESSENTIALS);
        assert!(!picks.can_toggle(11), "full, and 11 is not picked");
        assert!(picks.can_toggle(0), "a picked one can always be unpicked");
        assert!(picks.toggle(0));
        assert!(picks.can_toggle(11));
        assert!(!picks.toggle(99), "out of range");
    }

    #[test]
    fn existing_essentials_take_room() {
        assert_eq!(EssentialPicks::new(12, 1).count(), PRESELECTED - 1);
        let mut picks = EssentialPicks::new(12, MAX_ESSENTIALS - 1);
        assert_eq!(picks.count(), 0, "an import brought plenty");
        assert!(picks.toggle(5) && !picks.toggle(6), "room for one");
        let mut full = EssentialPicks::new(12, MAX_ESSENTIALS);
        assert_eq!(full.count(), 0);
        assert!(!full.toggle(0));
        assert!(full.caption().starts_with("Your Essentials are full"));
    }

    #[test]
    fn caption_counts_calmly() {
        let picks = EssentialPicks::new(12, 0);
        let caption = picks.caption();
        assert!(caption.starts_with("4 of 8 picked."));
        assert!(!caption.contains('!'));
    }

    #[test]
    fn the_grid_fills_rows_of_four() {
        let tiles = pick_grid(6, 496.0);
        assert_eq!(tiles.len(), 6);
        assert!(
            (tiles[3].max_x() - 496.0).abs() <= 3.0,
            "a row spans the width"
        );
        assert!((tiles[4].x - tiles[0].x).abs() < 1e-9, "the fifth wraps");
        assert!((tiles[4].y - (PICK_TILE_HEIGHT + PICK_GAP)).abs() < 1e-9);
        assert!(tiles.iter().all(|t| t.width.fract() == 0.0));
    }
}
