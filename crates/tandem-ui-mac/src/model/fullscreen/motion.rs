//! How a page moves into and out of fullscreen.
//!
//! On the screen stage the page grows out of its sheet as the window grows to
//! the screen, and shrinks back into it on the way out. Both move together, so
//! the page never drifts. Inside a native fullscreen window, and with Reduce
//! Motion, nothing moves: the page dips out and back in with two short fades.

use super::{LeaveReason, Stage};
use crate::model::layout::Rect;
use crate::tokens::motion::{Ease, FAST, LAYOUT_MAX, LAYOUT_MIN};

/// A width and height.
pub type Size = (f64, f64);

/// The way a change into or out of fullscreen shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Motion {
    /// The window's frame animates, and the page follows it with
    /// [`cover_frame`].
    Grow {
        /// Seconds.
        duration: f64,
        /// The curve.
        ease: Ease,
    },
    /// Fade out, make the change at once, fade back in. Each half takes
    /// `half` seconds, easing in on the way out and out on the way in.
    Dip {
        /// Seconds for each fade.
        half: f64,
    },
}

/// How a page on `stage` enters, or leaves when `entering` is false.
pub fn motion(stage: Stage, entering: bool, reduce_motion: bool) -> Motion {
    match (stage, reduce_motion, entering) {
        (Stage::Screen, false, true) => Motion::Grow {
            duration: LAYOUT_MAX,
            ease: Ease::Out,
        },
        (Stage::Screen, false, false) => Motion::Grow {
            duration: LAYOUT_MIN,
            ease: Ease::In,
        },
        _ => Motion::Dip { half: FAST },
    }
}

/// How a page on `stage` leaves for `why`. `None` when it leaves at once:
/// the window is closing, or the page's tab already left a native window, so
/// there is nothing to fade.
pub fn leaving(stage: Stage, why: LeaveReason, reduce_motion: bool) -> Option<Motion> {
    match (stage, why) {
        (_, LeaveReason::WindowClosed) | (Stage::InWindow, LeaveReason::TabHidden) => None,
        _ => Some(motion(stage, false, reduce_motion)),
    }
}

/// How far the window has come from its own frame, `windowed`, to the screen
/// it covers, `screen`, as 0 to 1, when its content is `now` in size. It reads
/// the side that changes most. A window as big as the screen counts as there.
pub fn progress(windowed: Size, screen: Size, now: Size) -> f64 {
    let dw = screen.0 - windowed.0;
    let dh = screen.1 - windowed.1;
    let q = if dw.abs() >= dh.abs() {
        if dw.abs() < 0.5 {
            return 1.0;
        }
        (now.0 - windowed.0) / dw
    } else {
        (now.1 - windowed.1) / dh
    };
    q.clamp(0.0, 1.0)
}

/// Where the page sits in the window's content, top-left origin, while the
/// window is between its own frame and the screen. At the window's own size
/// it is on its `sheet`. At the screen's size it covers the screen. In between
/// it moves in step with the window, so the change reads as one motion.
pub fn cover_frame(sheet: Rect, windowed: Size, screen: Size, now: Size) -> Rect {
    let q = progress(windowed, screen, now);
    let lerp = |a: f64, b: f64| a + (b - a) * q;
    Rect::new(
        lerp(sheet.x, 0.0),
        lerp(sheet.y, 0.0),
        lerp(sheet.width, screen.0),
        lerp(sheet.height, screen.1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Size = (1280.0, 820.0);
    const SCREEN: Size = (1728.0, 1117.0);
    const SHEET: Rect = Rect::new(260.0, 8.0, 1012.0, 804.0);

    #[test]
    fn the_page_grows_out_of_its_sheet() {
        assert_eq!(cover_frame(SHEET, WINDOW, SCREEN, WINDOW), SHEET);
        assert_eq!(
            cover_frame(SHEET, WINDOW, SCREEN, SCREEN),
            Rect::new(0.0, 0.0, SCREEN.0, SCREEN.1)
        );
    }

    #[test]
    fn halfway_the_page_is_halfway() {
        let half = ((WINDOW.0 + SCREEN.0) / 2.0, (WINDOW.1 + SCREEN.1) / 2.0);
        let r = cover_frame(SHEET, WINDOW, SCREEN, half);
        assert!((r.x - SHEET.x / 2.0).abs() < 1e-9);
        assert!((r.width - (SHEET.width + SCREEN.0) / 2.0).abs() < 1e-9);
    }

    #[test]
    fn the_page_stays_inside_the_window_as_it_grows() {
        for step in 0..=10 {
            let t = f64::from(step) / 10.0;
            let now = (
                WINDOW.0 + (SCREEN.0 - WINDOW.0) * t,
                WINDOW.1 + (SCREEN.1 - WINDOW.1) * t,
            );
            let r = cover_frame(SHEET, WINDOW, SCREEN, now);
            assert!(r.x >= 0.0 && r.max_x() <= now.0 + 1e-9);
            assert!(r.y >= 0.0 && r.max_y() <= now.1 + 1e-9);
        }
    }

    #[test]
    fn progress_reads_the_side_that_changes_most() {
        // Only the height changes: a window as wide as the screen.
        let windowed = (SCREEN.0, 900.0);
        assert!((progress(windowed, SCREEN, (SCREEN.0, 1008.5)) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn progress_stays_between_zero_and_one() {
        assert_eq!(progress(WINDOW, SCREEN, (100.0, 100.0)), 0.0);
        assert_eq!(progress(WINDOW, SCREEN, (4000.0, 4000.0)), 1.0);
        assert_eq!(progress(SCREEN, SCREEN, WINDOW), 1.0);
    }

    #[test]
    fn growing_takes_a_layout_beat_and_never_bounces() {
        let Motion::Grow { duration, ease } = motion(Stage::Screen, true, false) else {
            panic!("entering the screen grows");
        };
        assert!((LAYOUT_MIN..=LAYOUT_MAX).contains(&duration));
        assert_eq!(ease, Ease::Out);
        let Motion::Grow { duration, ease } = motion(Stage::Screen, false, false) else {
            panic!("leaving the screen shrinks");
        };
        assert!((LAYOUT_MIN..=LAYOUT_MAX).contains(&duration));
        assert_eq!(ease, Ease::In);
    }

    #[test]
    fn a_closing_window_or_a_hidden_tab_leaves_at_once() {
        for stage in [Stage::Screen, Stage::InWindow] {
            assert_eq!(leaving(stage, LeaveReason::WindowClosed, false), None);
        }
        assert_eq!(
            leaving(Stage::InWindow, LeaveReason::TabHidden, false),
            None
        );
        // The window still has to shrink back, with the new tab on its sheet.
        assert!(matches!(
            leaving(Stage::Screen, LeaveReason::TabHidden, false),
            Some(Motion::Grow { .. })
        ));
        assert_eq!(
            leaving(Stage::InWindow, LeaveReason::Page, false),
            Some(Motion::Dip { half: FAST })
        );
    }

    #[test]
    fn reduce_motion_and_native_windows_only_fade() {
        for entering in [true, false] {
            assert_eq!(
                motion(Stage::Screen, entering, true),
                Motion::Dip { half: FAST }
            );
            for reduce in [true, false] {
                assert_eq!(
                    motion(Stage::InWindow, entering, reduce),
                    Motion::Dip { half: FAST }
                );
            }
        }
    }
}
