//! The replay's transport under the video: play and pause, one tick per step with
//! the step showing in the accent, and where it is, "3 of 8".

use super::*;
use crate::model::replay::{Shot, ticks};

/// Height of the row with the title and "Close".
pub(super) const HEADER: f64 = 44.0;

/// Height of the transport row.
pub(super) const FOOT: f64 = 48.0;

/// A tick's height.
const TICK: f64 = 4.0;

/// The transport's views.
pub(super) struct Transport {
    pub(super) play: Button,
    ticks: RefCell<Vec<Retained<Surface>>>,
    at: Retained<NSTextField>,
    parent: Retained<Surface>,
}

/// Where the card and its controls sit in the replay's host.
#[derive(Debug, Clone, Default)]
pub(super) struct Spots {
    pub(super) card: Rect,
    pub(super) screen: Rect,
    pub(super) close: Rect,
    pub(super) play: Option<Rect>,
}

impl Spots {
    /// The control at `x`, `y`.
    pub(super) fn part_at(&self, x: f64, y: f64) -> Option<Part> {
        if self.close.contains(x, y) {
            return Some(Part::Close);
        }
        self.play.filter(|p| p.contains(x, y)).map(|_| Part::Play)
    }
}

/// True when `x`, `y` is off the card, on the dimmed page.
pub(super) fn press_off(spots: &Spots, x: f64, y: f64) -> bool {
    !spots.card.contains(x, y)
}

/// The transport, in `body`.
pub(super) fn build(mtm: MainThreadMarker, body: &Retained<Surface>) -> Transport {
    let play = Button::new(mtm, body, Kind::Icon, Some("pause.fill"), "Pause");
    let at = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
    body.addSubview(&at);
    Transport {
        play,
        ticks: RefCell::new(Vec::new()),
        at,
        parent: body.clone(),
    }
}

impl State {
    /// Lays out the transport in `row` of the card for `shots`, the newest showing.
    /// Returns where play sits.
    pub(super) fn place_transport(&self, shots: &[Shot], row: Rect) -> Option<Rect> {
        let t = &self.ui.replay.transport;
        let steps = shots.len();
        let current = steps.saturating_sub(1);
        set_text(&t.at, &format!("{} of {steps}", current + 1));
        let edge = ((row.height - BUTTON) / 2.0).round();
        let play_x = space::S12;
        t.play.place_in(play_x, row.y, row.height);
        let at_w = text_width(&t.at);
        let at_x = row.width - space::S16 - at_w;
        place_label(&t.at, at_x, at_w, row.height);
        t.at.setFrameOrigin(NSPoint::new(at_x, t.at.frame().origin.y + row.y));
        let from = play_x + BUTTON + space::S12;
        let to = at_x - space::S16;
        let mut views = t.ticks.borrow_mut();
        let spans = ticks((to - from).max(0.0), steps);
        while views.len() < spans.len() {
            let tick = Surface::new(self.mtm, Fill::Track, TICK / 2.0);
            tick.set_passive(true);
            t.parent.addSubview(&tick);
            views.push(tick);
        }
        for (i, view) in views.iter().enumerate() {
            let Some(span) = spans.get(i) else {
                view.setHidden(true);
                continue;
            };
            let fill = match i.cmp(&current) {
                std::cmp::Ordering::Less => Fill::Status(Color::Ink3),
                std::cmp::Ordering::Equal => Fill::Status(Color::Accent),
                std::cmp::Ordering::Greater => Fill::Track,
            };
            view.set_fill(fill);
            view.setFrame(ns_rect(Rect::new(
                from + span.x,
                row.y + ((row.height - TICK) / 2.0).round(),
                span.width,
                TICK,
            )));
            view.setHidden(false);
        }
        Some(Rect::new(play_x, row.y + edge, BUTTON, BUTTON))
    }
}
