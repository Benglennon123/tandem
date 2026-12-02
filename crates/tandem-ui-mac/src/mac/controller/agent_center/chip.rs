//! The page's buttons: a hairline outline at rest, or filled for the one strong
//! action. Pause, Stop, Go to, Take over and Hand back are all chips.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::mac::style::{center_text, color, label, set_text, text_width};
use crate::mac::views::{Fill, Outline, Surface};
use crate::tokens::{Color, Face, HAIRLINE, TypeStyle, Weight, radius, space, text};

/// How a chip looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ChipLook {
    /// A hairline outline with ink words.
    Outline,
    /// A hairline outline with `danger` words: Stop, before it asks.
    Danger,
    /// Filled with ink, `sheet` words: the one strong action.
    Strong,
    /// Filled with `danger`: Stop, once it asks.
    StrongDanger,
}

/// A drawn chip: its tile and its words.
pub(super) struct Chip {
    pub(super) tile: Retained<Surface>,
    name: Retained<NSTextField>,
    style: TypeStyle,
}

impl Chip {
    /// A chip reading `words`, `height` points high, in `parent`.
    pub(super) fn new(
        mtm: MainThreadMarker,
        parent: &NSView,
        words: &str,
        look: ChipLook,
        small: bool,
    ) -> Self {
        let base = if small { text::SMALL } else { text::BODY };
        let style = TypeStyle {
            weight: Weight::Medium,
            ..base
        };
        let tile = Surface::new(mtm, Fill::Clear, radius::CONTROL);
        let name = label(mtm, words, style, Face::Ui, Color::Ink);
        center_text(&name);
        tile.addSubview(&name);
        parent.addSubview(&tile);
        let chip = Self { tile, name, style };
        chip.set_look(look);
        chip
    }

    /// Changes its words.
    pub(super) fn set_words(&self, words: &str) {
        set_text(&self.name, words);
    }

    /// Changes how it looks.
    pub(super) fn set_look(&self, look: ChipLook) {
        let (fill, outline, tint) = match look {
            ChipLook::Outline => (Fill::Clear, Some(Color::Rule), Color::Ink),
            ChipLook::Danger => (Fill::Clear, Some(Color::Rule), Color::Danger),
            ChipLook::Strong => (Fill::Status(Color::Ink), None, Color::Sheet),
            ChipLook::StrongDanger => (Fill::Status(Color::Danger), None, Color::Sheet),
        };
        self.tile.set_fill(fill);
        self.tile.set_outline(outline.map(|color| Outline {
            color,
            width: HAIRLINE,
        }));
        self.name.setTextColor(Some(&color(tint)));
    }

    /// The width it needs for its words.
    pub(super) fn width(&self) -> f64 {
        let pad = if self.style.size < text::BODY.size {
            space::S12
        } else {
            space::S16
        };
        (text_width(&self.name) + 2.0 * pad).ceil()
    }

    /// Places it with its top left at `x`, `y`, `height` high. Returns its width.
    pub(super) fn place(&self, x: f64, y: f64, height: f64) -> f64 {
        let width = self.width();
        self.tile
            .setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)));
        let line = self.style.line;
        self.name.setFrame(NSRect::new(
            NSPoint::new(0.0, ((height - line) / 2.0).round()),
            NSSize::new(width, line),
        ));
        width
    }

    /// Shows or hides it.
    pub(super) fn set_hidden(&self, hidden: bool) {
        self.tile.setHidden(hidden);
    }
}
