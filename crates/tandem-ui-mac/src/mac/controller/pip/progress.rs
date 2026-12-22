//! The music player's line: how far the song is. It steps once a second while the song
//! plays, and not at all while it is paused, so it costs next to nothing.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use objc2_foundation::NSTimer;

use crate::mac::style::ns_rect;
use crate::mac::views::{Fill, Surface};
use crate::model::layout::Rect;
use crate::model::music_player::Position;
use crate::tokens::pip::LINE;

/// Seconds between two steps.
const STEP: f64 = 1.0;

/// What the line draws from.
struct Line {
    track: Retained<Surface>,
    played: Retained<Surface>,
    /// How far the song was, when that was told, and whether it plays.
    place: Cell<Option<(Position, Instant, bool)>>,
}

impl Line {
    fn draw(&self) {
        let place = self.place.get();
        self.track.setHidden(place.is_none());
        let Some((position, told, playing)) = place else {
            return;
        };
        let share = position.share(told.elapsed(), playing);
        let full = self.track.bounds().size.width;
        let width = if share > 0.0 {
            (full * share).max(LINE)
        } else {
            0.0
        };
        self.played
            .setFrame(ns_rect(Rect::new(0.0, 0.0, width, LINE)));
    }
}

/// The line and the timer that moves it.
pub(super) struct Progress {
    line: Rc<Line>,
    timer: RefCell<Option<Retained<NSTimer>>>,
}

impl Progress {
    /// Makes the line in `parent`, hidden until a song says how far it is.
    pub(super) fn new(mtm: MainThreadMarker, parent: &NSView) -> Self {
        let track = Surface::decoration(mtm, Fill::Track, LINE / 2.0);
        let fill = Fill::Primary {
            hovered: false,
            pressed: false,
        };
        let played = Surface::decoration(mtm, fill, LINE / 2.0);
        track.addSubview(&played);
        track.setHidden(true);
        parent.addSubview(&track);
        Self {
            line: Rc::new(Line {
                track,
                played,
                place: Cell::new(None),
            }),
            timer: RefCell::default(),
        }
    }

    /// Puts the line at `frame`.
    pub(super) fn place(&self, frame: Rect) {
        self.line.track.setFrame(ns_rect(frame));
        self.line.draw();
    }

    /// Shows `position`, told now, and moves on from it while the song is `playing`.
    pub(super) fn show(&self, position: Option<Position>, playing: bool) {
        self.line
            .place
            .set(position.map(|p| (p, Instant::now(), playing)));
        self.line.draw();
        self.stop();
        if position.is_none() || !playing {
            return;
        }
        let line = Rc::clone(&self.line);
        let step = RcBlock::new(move |_| line.draw());
        // SAFETY: the timer runs on this run loop, the main one, where the views live.
        let timer =
            unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(STEP, true, &step) };
        // Room for macOS to run it together with other work.
        timer.setTolerance(STEP / 4.0);
        self.timer.replace(Some(timer));
    }

    fn stop(&self) {
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        self.stop();
    }
}
