//! The ask in the agent panel's steps: why the agent asks, then the buttons that
//! answer it, under the line that says what it wants to do.
//!
//! The buttons are the human's, so they are ink: Allow filled, the others on
//! `wash`. They flow onto a second row when the panel is too narrow. They sit in
//! the trail's host, which never takes keyboard focus, so Return in the page never
//! allows anything.

use std::cell::{Cell, RefCell};

use tandem_core::Ask;

use super::super::pill::button::{BUTTON, Button, Kind};
use super::*;
use crate::model::approval::{self, flow};
use crate::model::pill::{Part, Press, hit};

/// The ask's views, and what the pointer is doing to its buttons.
pub(in crate::mac::controller) struct AskViews {
    /// Why it asks, such as "On opentable.co.uk. This can't be undone."
    message: Retained<NSTextField>,
    /// One button per choice, in the order the panel shows them.
    buttons: Vec<(Choice, Button)>,
    /// The choices the shown ask offers, in order.
    offered: RefCell<Vec<Choice>>,
    spots: RefCell<Vec<(Part, Rect)>>,
    press: Cell<Press>,
}

impl AskViews {
    /// The views, hidden, in `parent`.
    pub(super) fn new(mtm: MainThreadMarker, parent: &NSView) -> Self {
        let message = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
        message.setFont(Some(&font(mtm, text::SMALL, Face::Ui)));
        message.setTextColor(Some(&color(Color::Ink2)));
        message.setSelectable(false);
        message.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByWordWrapping);
        message.setHidden(true);
        parent.addSubview(&message);
        let buttons = [
            (Choice::Accept, Kind::Primary),
            (Choice::Also, Kind::Wash),
            (Choice::Decline, Kind::Wash),
        ]
        .into_iter()
        .map(|(choice, kind)| {
            let button = Button::new(mtm, parent, kind, None, "");
            button.body.setHidden(true);
            (choice, button)
        })
        .collect();
        Self {
            message,
            buttons,
            offered: RefCell::new(Vec::new()),
            spots: RefCell::new(Vec::new()),
            press: Cell::new(Press::default()),
        }
    }

    /// Fills in the words for `ask`.
    pub(in crate::mac::controller) fn set(&self, ask: &Ask) {
        let copy = approval::copy(ask);
        set_text(&self.message, &copy.message);
        let offered = approval::panel_buttons(&copy);
        for (choice, button) in &self.buttons {
            if let Some((word, _)) = offered.iter().find(|(_, c)| c == choice) {
                button.set_word(word);
            }
        }
        *self.offered.borrow_mut() = offered.into_iter().map(|(_, c)| c).collect();
    }

    /// The message's height across `width`, wrapped.
    fn message_height(&self, width: f64) -> f64 {
        let bounds = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, 10_000.0));
        self.message.cell().map_or(text::SMALL.line, |c| {
            c.cellSizeForBounds(bounds).height.ceil()
        })
    }

    /// The offered buttons, in order.
    fn shown(&self) -> Vec<(Choice, &Button)> {
        self.offered
            .borrow()
            .iter()
            .filter_map(|c| self.buttons.iter().find(|(b, _)| b == c))
            .map(|(c, b)| (*c, b))
            .collect()
    }

    /// Where `choice`'s button sits in the steps, if the ask shows it.
    pub(in crate::mac::controller) fn spot(&self, choice: Choice) -> Option<Rect> {
        self.spots
            .borrow()
            .iter()
            .find(|(part, _)| *part == Part::Ask(choice))
            .map(|(_, rect)| *rect)
    }

    /// The ask's height across `width`, with the gap under it. Call after
    /// [`AskViews::set`].
    pub(in crate::mac::controller) fn height(&self, width: f64) -> f64 {
        let widths: Vec<f64> = self.shown().iter().map(|(_, b)| b.width()).collect();
        let (_, buttons) = flow(&widths, width, space::S8, BUTTON);
        self.message_height(width) + space::S12 + buttons + space::S16
    }

    /// Puts the ask at `x`, `top`, `width` across, and shows it.
    pub(in crate::mac::controller) fn place(&self, x: f64, top: f64, width: f64) {
        let message_h = self.message_height(width);
        self.message
            .setFrame(ns_rect(Rect::new(x, top, width, message_h)));
        self.message.setHidden(false);
        let shown = self.shown();
        let widths: Vec<f64> = shown.iter().map(|(_, b)| b.width()).collect();
        let (placed, _) = flow(&widths, width, space::S8, BUTTON);
        let buttons_top = top + message_h + space::S12;
        let mut spots = Vec::with_capacity(shown.len());
        for (choice, button) in &self.buttons {
            button.body.setHidden(true);
            let at = shown.iter().position(|(c, _)| c == choice);
            if let Some(i) = at {
                let frame = Rect::new(
                    x + placed[i].x,
                    buttons_top + placed[i].y,
                    widths[i],
                    BUTTON,
                );
                button.place_box(frame);
                button.body.setHidden(false);
                spots.push((Part::Ask(*choice), frame));
            }
        }
        *self.spots.borrow_mut() = spots;
        self.paint();
    }

    /// Hides the ask.
    pub(in crate::mac::controller) fn hide(&self) {
        self.message.setHidden(true);
        for (_, button) in &self.buttons {
            button.body.setHidden(true);
        }
        self.spots.borrow_mut().clear();
        self.press.set(Press::default());
    }

    /// Paints each button's hover and press.
    fn paint(&self) {
        let press = self.press.get();
        for (choice, button) in &self.buttons {
            button.show(press, Part::Ask(*choice));
        }
    }
}

impl State {
    /// The pointer did `kind` at `x`, `y` on the steps. A click on one of the
    /// ask's buttons answers it.
    pub(in crate::mac::controller) fn ask_pointer(
        &mut self,
        kind: Pointer,
        x: f64,
        y: f64,
    ) -> bool {
        let ask = &self.ui.approval.ask;
        let over = hit(&ask.spots.borrow(), x, y);
        let mut press = ask.press.get();
        let clicked = match kind {
            Pointer::Moved | Pointer::Dragged => {
                press.moved(over);
                None
            }
            Pointer::Exited => {
                press.left();
                None
            }
            Pointer::Down => {
                press.down(over);
                None
            }
            Pointer::Up => press.up(over),
            _ => return true,
        };
        ask.press.set(press);
        ask.paint();
        if let Some(Part::Ask(choice)) = clicked
            && let Some((tab, _)) = self.panel_ask()
        {
            self.answer_approval(tab, choice);
        }
        true
    }
}
