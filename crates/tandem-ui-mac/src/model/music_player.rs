//! The music player: the song a tab plays, in a small floating window with its controls.
//!
//! It is picture in picture for a tab with sound and no video. The rules for when it
//! shows are [`super::pip`]'s. The page stays in its tab and plays on. The AppKit side
//! is `mac::controller::pip::music`.

use std::time::Duration;

use super::layout::Rect;
use super::pip::{Button, Kind};
use crate::tokens::pip::{COVER, LINE, MUSIC, MUSIC_PAD, SCREEN_INSET};
use crate::tokens::{space, text};

/// The song a page plays, as the page tells macOS.
#[derive(Debug, Clone, PartialEq)]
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
    /// The address of its cover. Empty if it has none.
    pub cover: String,
    /// How far it is, if the page tells.
    pub position: Option<Position>,
}

/// How far a song was when its page told.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    /// Seconds from its start.
    pub at: f64,
    /// Its length in seconds.
    pub length: f64,
    /// Seconds of song per second, while it plays.
    pub rate: f64,
}

impl Position {
    /// The share of the song played, from 0 to 1, `since` its page told. A paused song
    /// stays where it was.
    #[must_use]
    pub fn share(self, since: Duration, playing: bool) -> f64 {
        if self.length <= 0.0 {
            return 0.0;
        }
        let on = if playing {
            since.as_secs_f64() * self.rate
        } else {
            0.0
        };
        ((self.at + on) / self.length).clamp(0.0, 1.0)
    }
}

/// What the human pressed on the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackAction {
    /// Plays or pauses.
    Toggle,
    /// Goes to the song before.
    Previous,
    /// Goes to the next song.
    Next,
}

/// Where the player opens: in the bottom right of `visible`, the screen's area clear of
/// the Dock and menu bar, with the origin at the bottom left.
#[must_use]
pub fn player_frame(visible: Rect) -> Rect {
    let width = MUSIC.0.min(visible.width - 2.0 * SCREEN_INSET);
    Rect::new(
        visible.x + visible.width - width - SCREEN_INSET,
        visible.y + SCREEN_INSET,
        width,
        MUSIC.1,
    )
}

/// Where the cover sits, top-left origin.
#[must_use]
pub fn cover_frame() -> Rect {
    Rect::new(MUSIC_PAD, MUSIC_PAD, COVER, COVER)
}

/// The left edge of everything beside the cover.
const BESIDE: f64 = MUSIC_PAD + COVER + MUSIC_PAD;

/// The middle of the names and the controls, with the line under them.
const MIDDLE: f64 = MUSIC_PAD + (COVER - LINE - space::S8) / 2.0;

/// Where a button sits in a player of this size: the controls in a row at the right,
/// close at the cover's corner and the way back on the cover.
pub(super) fn button_frame(button: Button, width: f64, _height: f64) -> Rect {
    let size = button.size(Kind::Music);
    let small = Button::Next.size(Kind::Music);
    let next = width - MUSIC_PAD - small;
    let play = next - space::S4 - Button::Play.size(Kind::Music);
    let x = match button {
        Button::Close => return Rect::new(space::S4, space::S4, size, size),
        Button::Back => {
            let inset = MUSIC_PAD + (COVER - size) / 2.0;
            return Rect::new(inset, inset, size, size);
        }
        Button::Next => next,
        Button::Play => play,
        Button::Previous => play - space::S4 - small,
    };
    Rect::new(x, MIDDLE - size / 2.0, size, size)
}

/// Where the song's name and its artist sit in a player of `width`. With no artist the
/// name takes the middle.
#[must_use]
pub fn name_frames(width: f64, has_artist: bool) -> [Rect; 2] {
    let room = button_frame(Button::Previous, width, MUSIC.1).x - MUSIC_PAD - BESIDE;
    let (title, artist) = (text::TITLE.line, text::BODY.line);
    let tall = title + if has_artist { artist } else { 0.0 };
    let top = (MIDDLE - tall / 2.0).round();
    [
        Rect::new(BESIDE, top, room.max(0.0), title),
        Rect::new(BESIDE, top + title, room.max(0.0), artist),
    ]
}

/// Where the line that shows how far the song is runs in a player of `width`: level with
/// the foot of the cover.
#[must_use]
pub fn line_frame(width: f64) -> Rect {
    let y = MUSIC_PAD + COVER - LINE;
    Rect::new(BESIDE, y, (width - MUSIC_PAD - BESIDE).max(0.0), LINE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::pip::{MUSIC_MIN, MUSIC_MOST};

    fn right(r: Rect) -> f64 {
        r.x + r.width
    }

    fn bottom(r: Rect) -> f64 {
        r.y + r.height
    }

    #[test]
    fn it_opens_in_the_bottom_right() {
        let frame = player_frame(Rect::new(0.0, 80.0, 1440.0, 800.0));
        assert!((frame.height - MUSIC.1).abs() < 1e-9);
        assert!((right(frame) - (1440.0 - SCREEN_INSET)).abs() < 1e-9);
        assert!((frame.y - (80.0 + SCREEN_INSET)).abs() < 1e-9);
    }

    #[test]
    fn nothing_overlaps_at_any_width() {
        for width in [MUSIC_MIN, MUSIC.0, MUSIC_MOST] {
            let line = line_frame(width);
            for name in name_frames(width, true) {
                assert!(name.x >= right(cover_frame()));
                assert!(right(name) <= button_frame(Button::Previous, width, MUSIC.1).x);
                assert!(name.width > 80.0, "{width}");
                assert!(bottom(name) <= line.y);
            }
            assert!(bottom(button_frame(Button::Play, width, MUSIC.1)) <= line.y);
            assert!(right(line) <= width - MUSIC_PAD + 1e-9);
        }
    }

    #[test]
    fn close_and_the_way_back_do_not_meet() {
        let close = button_frame(Button::Close, MUSIC.0, MUSIC.1);
        let back = button_frame(Button::Back, MUSIC.0, MUSIC.1);
        assert!(right(close) <= back.x && bottom(close) <= back.y);
        assert!(right(back) <= right(cover_frame()));
    }

    #[test]
    fn a_song_moves_only_while_it_plays() {
        let place = Position {
            at: 30.0,
            length: 120.0,
            rate: 1.0,
        };
        let later = Duration::from_secs(30);
        assert!((place.share(later, true) - 0.5).abs() < 1e-9);
        assert!((place.share(later, false) - 0.25).abs() < 1e-9);
        assert!((place.share(Duration::from_secs(900), true) - 1.0).abs() < 1e-9);
    }
}
