//! The page's own color, seen through the active tab.
//!
//! The active tab is a hole in the sidebar's paper, so it takes the color the page
//! shows beside it. The title still has to read, so the row's ink follows that
//! color and not the window's appearance. The page is asked again as it moves:
//! [`Follow`] is the clock. The app asks the engine, see `mac::controller::see_through`.

use std::time::Duration;

use crate::tokens::{Color, Rgb, TAB_GLASS, TAB_GLASS_DARK};

/// Where to read a page's color, as fractions of the page view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PagePoint {
    /// Across, from the left.
    pub x: f64,
    /// Down, from the top.
    pub y: f64,
    /// How tall the row beside it is.
    pub height: f64,
}

impl PagePoint {
    /// The point at (`x`, `y`) beside a row `height` tall, in a page view `size`
    /// wide and tall. Held inside the page. `None` for a view with no size.
    #[must_use]
    pub fn new(x: f64, y: f64, height: f64, size: (f64, f64)) -> Option<Self> {
        (size.0 > 0.0 && size.1 > 0.0).then(|| Self {
            x: (x / size.0).clamp(0.0, 1.0),
            y: (y / size.1).clamp(0.0, 1.0),
            height: height / size.1,
        })
    }
}

/// True when a row in this color reads best with the dark appearance's ink.
#[must_use]
pub fn wants_dark(page: Rgb) -> bool {
    let ink = Color::Ink.pair();
    page.contrast(ink.dark) > page.contrast(ink.light)
}

/// How much brighter macOS's clear glass makes a dark page behind it, out of 255.
/// Measured on macOS 27 over `#0f0f0f` and `#222429`.
const GLASS_LIFT: f64 = 31.0;

/// The color to lay over the glass, and its opacity, so the tab comes out in the
/// color of `page`. Glass brightens a dark page, so there the color is darker by as
/// much. A light page is as bright as it gets.
#[must_use]
pub fn glass_tint(page: Rgb) -> (Rgb, f64) {
    if !wants_dark(page) {
        return (page, TAB_GLASS);
    }
    let over = GLASS_LIFT * (1.0 - TAB_GLASS_DARK) / TAB_GLASS_DARK;
    // At most 8, so the cast holds.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let over = over.round() as u8;
    let tint = Rgb {
        r: page.r.saturating_sub(over),
        g: page.g.saturating_sub(over),
        b: page.b.saturating_sub(over),
    };
    (tint, TAB_GLASS_DARK)
}

/// How often a moving page is asked.
const TICK: Duration = Duration::from_millis(100);
/// How long after it last moved a page is asked once more, for a color that eases.
const SETTLE: Duration = Duration::from_millis(400);

/// When to ask a page for its color again. Every time the clock runs out is one ask.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Follow {
    /// Nothing moved. No clock runs.
    #[default]
    Still,
    /// The page moves, and is asked every [`TICK`].
    Moving {
        /// It moved since the last ask.
        again: bool,
    },
    /// It stopped. One last ask is due.
    Settling,
}

impl Follow {
    /// The page moved or may look different. Returns the clock to start, if none
    /// runs that will do.
    pub fn moved(&mut self) -> Option<Duration> {
        let running = matches!(self, Self::Moving { .. });
        *self = Self::Moving { again: running };
        (!running).then_some(TICK)
    }

    /// The clock ran out and the page was asked. Returns the clock to start next.
    pub fn asked(&mut self) -> Option<Duration> {
        let (next, after) = match self {
            Self::Moving { again: true } => (Self::Moving { again: false }, Some(TICK)),
            Self::Moving { again: false } => (Self::Settling, Some(SETTLE)),
            Self::Still | Self::Settling => (Self::Still, None),
        };
        *self = next;
        after
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_over_a_dark_page_comes_out_in_its_color() {
        for page in [Rgb::hex(0x0F_0F0F), Rgb::hex(0x22_2429)] {
            let (tint, opacity) = glass_tint(page);
            for (seen, tint) in [(page.r, tint.r), (page.g, tint.g), (page.b, tint.b)] {
                let glass = f64::from(seen) + GLASS_LIFT;
                let out = f64::from(tint) * opacity + glass * (1.0 - opacity);
                assert!((out - f64::from(seen)).abs() < 1.0, "{out} for {seen}");
            }
        }
        let white = Rgb::hex(0xFF_FFFF);
        assert_eq!(glass_tint(white), (white, TAB_GLASS));
    }

    #[test]
    fn a_point_is_a_fraction_held_in_the_page() {
        let p = PagePoint::new(240.0, 300.0, 36.0, (1200.0, 600.0)).unwrap();
        assert_eq!((p.x, p.y, p.height), (0.2, 0.5, 0.06));
        // Docked, the row sits left of the page. The point holds to its edge.
        let p = PagePoint::new(-8.0, 900.0, 36.0, (1200.0, 600.0)).unwrap();
        assert_eq!((p.x, p.y), (0.0, 1.0));
        assert_eq!(PagePoint::new(0.0, 0.0, 36.0, (0.0, 600.0)), None);
    }

    #[test]
    fn the_title_reads_on_any_page() {
        assert!(wants_dark(Rgb::hex(0x202124)));
        assert!(!wants_dark(Rgb::hex(0xFFFFFF)));
        for step in (0..=0xFF).step_by(5) {
            for page in [
                step * 0x010101,
                step << 16,
                step << 8,
                step,
                0xFFFF00 | step,
            ] {
                let page = Rgb::hex(page);
                let ink = Color::Ink.pair().pick(wants_dark(page));
                assert!(page.contrast(ink) >= 3.5, "{page:?}");
            }
        }
    }

    #[test]
    fn a_moving_page_is_asked_steadily_then_once_more() {
        let mut follow = Follow::default();
        assert_eq!(follow.moved(), Some(TICK));
        // More movement rides the clock that runs.
        assert_eq!(follow.moved(), None);
        assert_eq!(follow.asked(), Some(TICK));
        assert_eq!(follow.asked(), Some(SETTLE));
        assert_eq!(follow.asked(), None);
        assert_eq!(follow, Follow::Still);
    }

    #[test]
    fn moving_again_while_settling_starts_over() {
        let mut follow = Follow::Settling;
        assert_eq!(follow.moved(), Some(TICK));
        assert_eq!(follow.asked(), Some(SETTLE));
    }
}
