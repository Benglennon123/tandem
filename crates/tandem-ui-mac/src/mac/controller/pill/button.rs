//! A button in the agent panel and the replay: a quiet ghost with an icon and a
//! word, an icon alone, or the one primary, filled.
//!
//! Buttons are the human's, so they are never in the accent. Hover and press
//! show in the fill. The pointer is tracked by the surface that holds them, which
//! hit-tests through [`crate::model::pill`].

use super::*;

/// How a button looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::mac::controller) enum Kind {
    /// Clear at rest, `wash` under the pointer. `ink-2`, or `ink` when on.
    Ghost,
    /// An icon in a circle, as a ghost.
    Icon,
    /// On `wash` at rest, its word in `ink`.
    Wash,
    /// An icon in a circle, as the wash: the rail's open button, which has to
    /// read at a glance.
    WashIcon,
    /// Filled with `ink`, its icon and word in `sheet`.
    Primary,
    /// An icon in a circle, as the primary.
    PrimaryIcon,
}

impl Kind {
    fn icon_only(self) -> bool {
        matches!(self, Self::Icon | Self::PrimaryIcon | Self::WashIcon)
    }
}

/// A button's views.
pub(in crate::mac::controller) struct Button {
    pub(in crate::mac::controller) body: Retained<Surface>,
    icon: Option<Retained<NSImageView>>,
    text: Retained<NSTextField>,
    kind: Kind,
    /// What it opens is open.
    on: std::cell::Cell<bool>,
}

/// Height of a quiet button.
pub(in crate::mac::controller) const BUTTON: f64 = 28.0;

/// Size of a button's icon.
const ICON: f64 = 13.0;

impl Button {
    /// A button with an SF Symbol `icon`, a `word`, or both. An icon-only button
    /// shows its word as a tooltip.
    pub(in crate::mac::controller) fn new(
        mtm: MainThreadMarker,
        parent: &NSView,
        kind: Kind,
        icon: Option<&str>,
        word: &str,
    ) -> Self {
        let body = Surface::new(mtm, rest(kind), BUTTON / 2.0);
        body.set_passive(true);
        parent.addSubview(&body);
        let tint = match kind {
            Kind::Primary | Kind::PrimaryIcon => Color::Sheet,
            Kind::Wash | Kind::WashIcon => Color::Ink,
            Kind::Ghost | Kind::Icon => Color::Ink2,
        };
        let icon = icon.map(|name| {
            let view = symbol_view(mtm, name, ICON, Weight::Medium, tint);
            body.addSubview(&view);
            view
        });
        let style = TypeStyle {
            weight: Weight::Medium,
            ..text::BODY
        };
        let text = label(mtm, word, style, Face::Ui, tint);
        body.addSubview(&text);
        if kind.icon_only() {
            text.setHidden(true);
            body.setToolTip(Some(&NSString::from_str(word)));
        }
        Self {
            body,
            icon,
            text,
            kind,
            on: std::cell::Cell::new(false),
        }
    }

    /// Changes its word.
    pub(in crate::mac::controller) fn set_word(&self, word: &str) {
        set_text(&self.text, word);
        if self.kind.icon_only() {
            self.body.setToolTip(Some(&NSString::from_str(word)));
        }
    }

    /// Changes its icon.
    pub(in crate::mac::controller) fn set_icon(&self, name: &str) {
        if let Some(icon) = &self.icon {
            icon.setImage(symbol(name, ICON, Weight::Medium).as_deref());
        }
    }

    /// The width it needs at height [`BUTTON`].
    pub(in crate::mac::controller) fn width(&self) -> f64 {
        match (self.kind.icon_only(), &self.icon) {
            (true, _) => BUTTON,
            (false, Some(_)) => space::S12 + ICON + space::S8 + text_width(&self.text) + space::S16,
            (false, None) => space::S16 + text_width(&self.text) + space::S16,
        }
    }

    /// Puts it at `x`, centred in a row `row` high that starts at `top`, as wide
    /// as it needs.
    pub(in crate::mac::controller) fn place_in(&self, x: f64, top: f64, row: f64) {
        let y = top + ((row - BUTTON) / 2.0).round();
        self.place_box(Rect::new(x, y, self.width(), BUTTON));
    }

    /// Fills `frame`, its icon and word centred in it, and rounds it to a capsule.
    pub(in crate::mac::controller) fn place_box(&self, frame: Rect) {
        self.body.setFrame(ns_rect(frame));
        self.body.set_radius(frame.height / 2.0);
        let text_w = if self.kind.icon_only() {
            0.0
        } else {
            text_width(&self.text)
        };
        let icon_w = if self.icon.is_some() { ICON } else { 0.0 };
        let gap = if icon_w > 0.0 && text_w > 0.0 {
            space::S8
        } else {
            0.0
        };
        let mut x = ((frame.width - icon_w - gap - text_w) / 2.0).round();
        if let Some(icon) = &self.icon {
            let y = ((frame.height - ICON) / 2.0).round();
            icon.setFrame(ns_rect(Rect::new(x, y, ICON, ICON)));
            x += ICON + gap;
        }
        place_label(&self.text, x, text_w, frame.height);
    }

    /// Shows it on or off, such as the panel's fold while it is open.
    pub(in crate::mac::controller) fn set_on(&self, on: bool) {
        self.on.set(on);
    }

    /// Shows hover and press from `press` for the control `part`.
    pub(in crate::mac::controller) fn show(&self, press: Press, part: Part) {
        let hovered = press.hovered() == Some(part);
        let pressed = press.is_pressed(part);
        let on = self.on.get();
        let fill = match self.kind {
            Kind::Primary | Kind::PrimaryIcon => Fill::Primary { hovered, pressed },
            Kind::Wash | Kind::WashIcon => Fill::Wash { hovered, pressed },
            Kind::Ghost | Kind::Icon => Fill::Ghost {
                hovered,
                pressed,
                on,
            },
        };
        self.body.set_fill(fill);
        if matches!(self.kind, Kind::Ghost | Kind::Icon) {
            let tint = color(if hovered || on {
                Color::Ink
            } else {
                Color::Ink2
            });
            self.text.setTextColor(Some(&tint));
            if let Some(icon) = &self.icon {
                icon.setContentTintColor(Some(&tint));
            }
        }
    }
}

/// The fill at rest.
fn rest(kind: Kind) -> Fill {
    let (hovered, pressed) = (false, false);
    match kind {
        Kind::Primary | Kind::PrimaryIcon => Fill::Primary { hovered, pressed },
        Kind::Wash | Kind::WashIcon => Fill::Wash { hovered, pressed },
        Kind::Ghost | Kind::Icon => Fill::Ghost {
            hovered,
            pressed,
            on: false,
        },
    }
}
