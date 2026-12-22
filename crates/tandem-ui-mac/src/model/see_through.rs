//! The page's own color, seen through the active tab.
//!
//! The active tab is a hole in the sidebar's paper, so it takes the color the page
//! shows beside it, or under it while the sidebar floats. The title still has to read, so the row's ink follows that
//! color and not the window's appearance. The page is asked again as it moves, and
//! for as long as the tab shows, since a page may change by itself: [`Follow`] is
//! the clock. The app asks the engine, see `mac::controller::see_through`.

use std::time::Duration;

use tandem_settings::SidebarSide;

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

/// How far across a page view `page` wide the middle of a sidebar `width` wide lies
/// while it floats over it on `side`. There the tab shows what is under it.
#[must_use]
pub fn under_sidebar(side: SidebarSide, width: f64, page: f64) -> f64 {
    match side {
        SidebarSide::Right => page - width / 2.0,
        _ => width / 2.0,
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

/// How often a page that moves or changes is asked while its tab shows: every frame,
/// so the tab and the page change as one.
const FRAME: Duration = Duration::from_millis(16);
/// How many frames after it last moved a page is still asked every frame, for a
/// color that eases. About half a second.
const FRAMES: u8 = 30;
/// How often a still page is asked while its tab shows. It may change by itself, and
/// the eye does not catch the tab this little behind.
const WATCH: Duration = Duration::from_millis(50);
/// How many of those asks a still page gets, about 30 seconds' worth.
const WATCHES: u16 = 600;
/// How often it is asked from then on, so a page left open all day costs next to
/// nothing.
const DOZE: Duration = Duration::from_millis(500);

/// How often a moving page is asked while nobody sees its tab, so the color is right
/// when the tab comes out.
const TICK: Duration = Duration::from_millis(100);
/// How long after it last moved such a page is asked once more.
const SETTLE: Duration = Duration::from_millis(400);

/// When to ask a page for its color again. Every time the clock runs out is one ask.
/// `shown` is true while a human can see the tab.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Follow {
    /// Nothing moved. No clock runs.
    #[default]
    Still,
    /// The page moves, and is asked often.
    Moving {
        /// How many more asks it gets.
        left: u8,
    },
    /// It stopped. One more ask is due, and for a shown tab more after it: `left` at
    /// [`WATCH`], then one every [`DOZE`].
    Settling {
        /// How many asks are left before it dozes.
        left: u16,
    },
}

impl Follow {
    /// The page moved or may look different. Returns the clock to start, if none
    /// runs that will do.
    pub fn moved(&mut self, shown: bool) -> Option<Duration> {
        let running = matches!(self, Self::Moving { .. });
        let (left, after) = if shown { (FRAMES, FRAME) } else { (1, TICK) };
        *self = Self::Moving { left };
        (!running).then_some(after)
    }

    /// The clock ran out and the page was asked. Returns the clock to start next. It
    /// keeps running while the tab is `shown`, for a page that changes by itself.
    pub fn asked(&mut self, shown: bool) -> Option<Duration> {
        let (next, after) = match *self {
            Self::Moving { left: left @ 1.. } if shown => {
                (Self::Moving { left: left - 1 }, Some(FRAME))
            }
            Self::Moving { left: 1 } => (Self::Moving { left: 0 }, Some(TICK)),
            Self::Settling { left: 0 } if shown => (*self, Some(DOZE)),
            Self::Settling { left } if shown => (Self::Settling { left: left - 1 }, Some(WATCH)),
            _ if shown => (Self::Settling { left: WATCHES }, Some(WATCH)),
            Self::Moving { .. } => (Self::Settling { left: 0 }, Some(SETTLE)),
            Self::Still | Self::Settling { .. } => (Self::Still, None),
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
    fn a_moving_page_nobody_sees_is_asked_steadily_then_once_more() {
        let mut follow = Follow::default();
        assert_eq!(follow.moved(false), Some(TICK));
        // More movement rides the clock that runs.
        assert_eq!(follow.moved(false), None);
        assert_eq!(follow.asked(false), Some(TICK));
        assert_eq!(follow.asked(false), Some(SETTLE));
        assert_eq!(follow.asked(false), None);
        assert_eq!(follow, Follow::Still);
    }

    #[test]
    fn a_shown_page_is_asked_every_frame_then_watched() {
        let mut follow = Follow::default();
        assert_eq!(follow.moved(true), Some(FRAME));
        for _ in 0..FRAMES {
            assert_eq!(follow.asked(true), Some(FRAME));
        }
        for _ in 0..=WATCHES {
            assert_eq!(follow.asked(true), Some(WATCH));
        }
        // Still for long, it dozes.
        assert_eq!(follow.asked(true), Some(DOZE));
        // Movement does not wait for the slower clock.
        assert_eq!(follow.moved(true), Some(FRAME));
    }

    #[test]
    fn the_clock_stops_once_the_tab_is_gone() {
        for mut follow in [
            Follow::Moving { left: FRAMES },
            Follow::Settling { left: WATCHES },
        ] {
            let asks = (0..5).take_while(|_| follow.asked(false).is_some()).count();
            assert!(asks < 3);
            assert_eq!(follow, Follow::Still);
        }
    }

    #[test]
    fn a_floating_tab_reads_the_page_under_it() {
        assert_eq!(under_sidebar(SidebarSide::Left, 240.0, 1200.0), 120.0);
        assert_eq!(under_sidebar(SidebarSide::Right, 240.0, 1200.0), 1080.0);
    }

    #[test]
    fn moving_again_while_settling_starts_over() {
        let mut follow = Follow::Settling { left: 0 };
        assert_eq!(follow.moved(false), Some(TICK));
    }
}
