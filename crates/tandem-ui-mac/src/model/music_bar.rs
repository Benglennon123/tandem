//! The music bar: the song a tab plays, in a slim floating bar with its controls.
//!
//! It is picture in picture for a tab with sound and no video. The rules for when it
//! shows are [`super::pip`]'s. The page stays in its tab and plays on. The AppKit side
//! is `mac::controller::pip::music`.

use super::layout::Rect;
use super::pip::{Button, Kind};
use crate::tokens::pip::{BAR, MUSIC, PAD, SCREEN_INSET};

/// The song a page plays, as the page tells macOS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// The song's name.
    pub title: String,
    /// Who plays it. May be empty.
    pub artist: String,
    /// Whether it plays now.
    pub playing: bool,
    /// The page can go to the song before.
    pub previous: bool,
    /// The page can go to the next song.
    pub next: bool,
}

/// What the human pressed on the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackAction {
    /// Plays or pauses.
    Toggle,
    /// Goes to the song before.
    Previous,
    /// Goes to the next song.
    Next,
}

/// Where the bar opens: in the bottom right of `visible`, the screen's area clear of
/// the Dock and menu bar, with the origin at the bottom left.
#[must_use]
pub fn bar_frame(visible: Rect) -> Rect {
    let width = MUSIC.min(visible.width - 2.0 * SCREEN_INSET);
    Rect::new(
        visible.x + visible.width - width - SCREEN_INSET,
        visible.y + SCREEN_INSET,
        width,
        BAR,
    )
}

/// Where the name and the artist sit in a bar of `width`, as `(x, width)` each, for text
/// that needs `title` and `artist`. The name comes first. The artist gets what is left,
/// and nothing when that is too little to read.
#[must_use]
pub fn text_spans(width: f64, title: f64, artist: f64) -> [(f64, f64); 2] {
    let left = Button::Close.frame(Kind::Music, width, BAR);
    let right = Button::Previous.frame(Kind::Music, width, BAR);
    let x = left.x + left.width + PAD;
    let room = (right.x - PAD - x).max(0.0);
    let title = title.min(room);
    let rest = room - title - PAD;
    let artist = if rest < artist.min(BAR) {
        0.0
    } else {
        artist.min(rest)
    };
    [(x, title), (x + title + PAD, artist)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_opens_slim_in_the_bottom_right() {
        let frame = bar_frame(Rect::new(0.0, 80.0, 1440.0, 800.0));
        assert!((frame.height - BAR).abs() < 1e-9);
        assert!((frame.x + frame.width - (1440.0 - SCREEN_INSET)).abs() < 1e-9);
        assert!((frame.y - (80.0 + SCREEN_INSET)).abs() < 1e-9);
    }

    #[test]
    fn the_name_comes_first_and_nothing_meets_the_buttons() {
        let end = Button::Previous.frame(Kind::Music, MUSIC, BAR).x;
        for (title, artist) in [(40.0, 80.0), (150.0, 400.0), (900.0, 80.0)] {
            let [(tx, tw), (ax, aw)] = text_spans(MUSIC, title, artist);
            assert!(tx + tw < end, "{title}");
            assert!(aw <= 0.0 || ax + aw < end, "{artist}");
        }
        assert!((text_spans(MUSIC, 40.0, 80.0)[0].1 - 40.0).abs() < 1e-9);
        assert!(text_spans(MUSIC, 900.0, 80.0)[1].1 <= 0.0);
    }
}
