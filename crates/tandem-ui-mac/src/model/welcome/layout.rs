//! Where the welcome's parts sit in the window.
//!
//! The welcome fills the whole window. One column, centred, holds the progress
//! row, the serif title, the line under it, the step's body and the buttons. The
//! title rests at the same height on every step, so only the body changes as the
//! human moves on. All rectangles use a top-left origin with y growing down.

use crate::model::layout::Rect;
use crate::tokens::space;

/// `welcome-column`: the widest the welcome's column grows.
pub const COLUMN: f64 = 640.0;
/// `welcome-progress`: the thickness of the progress track and bar.
pub const PROGRESS_HEIGHT: f64 = 2.0;
/// `welcome-shift`: how far a new step slides as it fades in.
pub const SHIFT: f64 = space::S24;
/// `welcome-button`: the height of the welcome's buttons.
pub const BUTTON_HEIGHT: f64 = 40.0;

/// Space between the window edge and the column, and above the progress row.
const GUTTER: f64 = space::S48;
/// Where the title rests, as a share of the window height, when there is room.
const TITLE_AT: f64 = 0.22;

/// The measured heights the layout needs from the views.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WelcomeHeights {
    /// The title, wrapped to the column.
    pub title: f64,
    /// The line under the title, wrapped to the column.
    pub subtitle: f64,
    /// The step's body. Zero on the greeting.
    pub body: f64,
    /// A button, and the progress row that holds the Skip button.
    pub control: f64,
}

/// Every frame of the welcome.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WelcomeLayout {
    /// The column. Text and the body are this wide at most.
    pub column: Rect,
    /// The row that holds "2 of 4" on the left and Skip on the right.
    pub top_row: Rect,
    /// The full progress track, in `rule`.
    pub track: Rect,
    /// The title.
    pub title: Rect,
    /// The line under the title.
    pub subtitle: Rect,
    /// The step's body.
    pub body: Rect,
    /// The row that holds Back on the left and the next button on the right.
    pub footer: Rect,
}

impl WelcomeLayout {
    /// Lays out the welcome in a window `width` by `height` points.
    #[must_use]
    pub fn new(width: f64, height: f64, h: WelcomeHeights) -> Self {
        let col_width = (width - 2.0 * GUTTER).clamp(0.0, COLUMN);
        let x = ((width - col_width) / 2.0).max(0.0);
        let top_row = Rect::new(x, GUTTER, col_width, h.control);
        let track = Rect::new(
            x,
            top_row.y + top_row.height + space::S12,
            col_width,
            PROGRESS_HEIGHT,
        );
        let below_track = track.y + track.height;
        let highest = below_track + space::S32;

        // Everything from the title to the bottom of the buttons.
        let body_gap = if h.body > 0.0 { space::S48 } else { 0.0 };
        let block = h.title + space::S16 + h.subtitle + body_gap + h.body + space::S48 + h.control;
        let rest = (height * TITLE_AT).max(below_track + space::S48);
        // Lift the block if it would run past the bottom gutter, but never into the
        // progress row.
        let overflow = (rest + block - (height - GUTTER)).max(0.0);
        let title_y = (rest - overflow).max(highest);

        let title = Rect::new(x, title_y, col_width, h.title);
        let subtitle = Rect::new(x, title_y + h.title + space::S16, col_width, h.subtitle);
        let body = Rect::new(
            x,
            subtitle.y + subtitle.height + body_gap,
            col_width,
            h.body,
        );
        let natural = body.y + body.height + space::S48;
        // Keep the buttons in the window even when the body does not fit.
        let footer_y = natural.min((height - GUTTER - h.control).max(highest));
        let footer = Rect::new(x, footer_y, col_width, h.control);
        Self {
            column: Rect::new(x, 0.0, col_width, height),
            top_row,
            track,
            title,
            subtitle,
            body,
            footer,
        }
    }

    /// The filled part of the progress track for a fraction from 0 to 1.
    #[must_use]
    pub fn bar(&self, fraction: f64) -> Rect {
        Rect {
            width: self.track.width * fraction.clamp(0.0, 1.0),
            ..self.track
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEIGHTS: WelcomeHeights = WelcomeHeights {
        title: 64.0,
        subtitle: 26.0,
        body: 200.0,
        control: 32.0,
    };

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn the_column_is_centred_and_capped() {
        let l = WelcomeLayout::new(1600.0, 1000.0, HEIGHTS);
        assert!(close(l.column.width, COLUMN));
        assert!(close(l.column.x, (1600.0 - COLUMN) / 2.0));
        let narrow = WelcomeLayout::new(640.0, 1000.0, HEIGHTS);
        assert!(close(narrow.column.width, 640.0 - 2.0 * GUTTER));
        assert!(close(narrow.column.x, GUTTER));
    }

    #[test]
    fn parts_stack_top_down_without_overlap() {
        let l = WelcomeLayout::new(1440.0, 900.0, HEIGHTS);
        let order = [l.top_row, l.track, l.title, l.subtitle, l.body, l.footer];
        for pair in order.windows(2) {
            assert!(pair[0].y + pair[0].height <= pair[1].y, "{pair:?}");
        }
        assert!(l.footer.y + l.footer.height <= 900.0 - GUTTER);
    }

    #[test]
    fn the_title_rests_at_the_same_height_on_every_step() {
        let short = WelcomeLayout::new(
            1440.0,
            900.0,
            WelcomeHeights {
                body: 0.0,
                ..HEIGHTS
            },
        );
        let tall = WelcomeLayout::new(1440.0, 900.0, HEIGHTS);
        assert!(close(short.title.y, tall.title.y));
        assert!(close(short.title.y, 900.0 * TITLE_AT));
    }

    #[test]
    fn a_tall_body_lifts_the_block_but_keeps_the_buttons_on_screen() {
        let tall = WelcomeHeights {
            body: 520.0,
            ..HEIGHTS
        };
        let l = WelcomeLayout::new(1280.0, 820.0, tall);
        assert!(l.title.y < 820.0 * TITLE_AT);
        assert!(l.title.y >= l.track.y + l.track.height + space::S32);
        let tiny = WelcomeLayout::new(640.0, 420.0, tall);
        assert!(tiny.footer.y + tiny.footer.height <= 420.0 - GUTTER + 1e-9);
    }

    #[test]
    fn the_bar_fills_its_share_of_the_track() {
        let l = WelcomeLayout::new(1440.0, 900.0, HEIGHTS);
        assert!(close(l.bar(0.0).width, 0.0));
        assert!(close(l.bar(0.5).width, l.track.width / 2.0));
        assert!(close(l.bar(2.0).width, l.track.width));
        assert!(close(l.bar(0.5).x, l.track.x));
    }
}
