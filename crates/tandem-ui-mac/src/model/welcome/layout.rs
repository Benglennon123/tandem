//! Where the welcome's parts sit on the page sheet.
//!
//! One column, centred, holds the serif title, the line under it, the step's body
//! and the buttons. The title rests at the same height on every step, so only the
//! body changes as the human moves on. All rectangles use a top-left origin with y
//! growing down.

use crate::model::layout::Rect;
use crate::tokens::space;

/// `welcome-column`: how wide the welcome's column is, the same as a settings pane.
pub const COLUMN: f64 = crate::model::settings_page::BODY;
/// `welcome-shift`: how far a new step slides as it fades in.
pub const SHIFT: f64 = space::S24;
/// `welcome-button`: the height of the welcome's buttons.
pub const BUTTON_HEIGHT: f64 = 40.0;

/// Space kept between the column and the sheet's edges.
const GUTTER: f64 = space::S48;
/// Where the title rests, as a share of the sheet's height, when there is room.
const TITLE_AT: f64 = 0.16;

/// The measured heights the layout needs from the views.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WelcomeHeights {
    /// The title, wrapped to the column.
    pub title: f64,
    /// The line under the title, wrapped to the column.
    pub subtitle: f64,
    /// The step's body. Zero on a step with none.
    pub body: f64,
}

/// Every frame of the welcome.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WelcomeLayout {
    /// The title.
    pub title: Rect,
    /// The line under the title.
    pub subtitle: Rect,
    /// The step's body.
    pub body: Rect,
    /// The row with "2 of 4" and the way back on the left, and the buttons that
    /// move on at the right.
    pub footer: Rect,
}

impl WelcomeLayout {
    /// Lays out the welcome on a sheet `width` by `height` points.
    #[must_use]
    pub fn new(width: f64, height: f64, h: WelcomeHeights) -> Self {
        let x = ((width - COLUMN) / 2.0).round().max(space::S24);
        let gap = if h.body > 0.0 { space::S32 } else { 0.0 };
        let block = h.title + space::S12 + h.subtitle + gap + h.body + space::S32 + BUTTON_HEIGHT;
        let rest = (height * TITLE_AT).max(GUTTER);
        // Lift the block if it would run past the bottom gutter.
        let overflow = (rest + block - (height - GUTTER)).max(0.0);
        let title_y = (rest - overflow).max(space::S24).round();

        let title = Rect::new(x, title_y, COLUMN, h.title);
        let subtitle = Rect::new(x, title.max_y() + space::S12, COLUMN, h.subtitle);
        let body = Rect::new(x, subtitle.max_y() + gap, COLUMN, h.body);
        // Keep the buttons on the sheet even when the body does not fit.
        let footer_y = (body.max_y() + space::S32)
            .min(height - space::S24 - BUTTON_HEIGHT)
            .max(title_y);
        Self {
            title,
            subtitle,
            body,
            footer: Rect::new(x, footer_y, COLUMN, BUTTON_HEIGHT),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEIGHTS: WelcomeHeights = WelcomeHeights {
        title: 50.0,
        subtitle: 26.0,
        body: 200.0,
    };

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn the_column_is_centred_with_a_gutter_on_a_narrow_sheet() {
        let l = WelcomeLayout::new(1200.0, 900.0, HEIGHTS);
        assert!(close(l.title.x, (1200.0 - COLUMN) / 2.0));
        assert!(close(
            WelcomeLayout::new(400.0, 900.0, HEIGHTS).title.x,
            24.0
        ));
    }

    #[test]
    fn parts_stack_top_down_without_overlap() {
        let l = WelcomeLayout::new(1200.0, 900.0, HEIGHTS);
        for pair in [l.title, l.subtitle, l.body, l.footer].windows(2) {
            assert!(pair[0].max_y() <= pair[1].y, "{pair:?}");
        }
        assert!(l.footer.max_y() <= 900.0 - GUTTER);
    }

    #[test]
    fn the_title_rests_at_the_same_height_on_every_step() {
        let bare = WelcomeHeights {
            body: 0.0,
            ..HEIGHTS
        };
        let short = WelcomeLayout::new(1200.0, 900.0, bare);
        let tall = WelcomeLayout::new(1200.0, 900.0, HEIGHTS);
        assert!(close(short.title.y, tall.title.y));
        assert!(close(short.title.y, 900.0 * TITLE_AT));
    }

    #[test]
    fn a_tall_body_lifts_the_block_but_keeps_the_buttons_on_the_sheet() {
        let tall = WelcomeHeights {
            body: 460.0,
            ..HEIGHTS
        };
        let l = WelcomeLayout::new(1000.0, 740.0, tall);
        assert!(l.title.y < 740.0 * TITLE_AT);
        assert!(l.body.max_y() <= l.footer.y);
        let tiny = WelcomeLayout::new(640.0, 420.0, tall);
        assert!(tiny.footer.max_y() <= 420.0);
    }
}
