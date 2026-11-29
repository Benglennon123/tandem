//! Runs the motion of a page going into or out of fullscreen. The choice of
//! motion is [`crate::model::fullscreen::motion`].

use std::cell::Cell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSAnimatablePropertyContainer, NSView, NSWindow};
use objc2_foundation::NSRect;

use crate::mac::style::{animate_eased, animate_then};
use crate::tokens::motion::Ease;

/// What fades in a dip.
#[derive(Clone)]
pub(super) enum Fade {
    /// The whole window, while it moves to or from the screen.
    Window(Retained<NSWindow>),
    /// The page alone, while it moves on or off its sheet.
    Page(Retained<NSView>),
}

impl Fade {
    fn alpha(&self, alpha: f64, animated: bool) {
        match (self, animated) {
            (Self::Window(w), true) => w.animator().setAlphaValue(alpha),
            (Self::Window(w), false) => w.setAlphaValue(alpha),
            (Self::Page(v), true) => v.animator().setAlphaValue(alpha),
            (Self::Page(v), false) => v.setAlphaValue(alpha),
        }
    }
}

/// Animates the window's frame to `frame`, then runs `done`. The page follows
/// the window on each step through the window's resize.
pub(super) fn grow(
    window: &NSWindow,
    frame: NSRect,
    duration: f64,
    ease: Ease,
    done: impl Fn() + 'static,
) {
    window.setAlphaValue(1.0);
    animate_then(
        duration,
        ease,
        || window.animator().setFrame_display(frame, true),
        done,
    );
}

/// Fades `target` out over `half`, runs `change`, then fades it back in. A
/// later change bumps `generation` past `current`, and this one stops there.
pub(super) fn dip(
    target: Fade,
    half: f64,
    generation: Rc<Cell<u64>>,
    current: u64,
    change: impl Fn() + 'static,
) {
    let out = target.clone();
    animate_then(
        half,
        Ease::In,
        move || out.alpha(0.0, true),
        move || {
            if generation.get() != current {
                return;
            }
            change();
            let back = target.clone();
            animate_eased(half, Ease::Out, move || back.alpha(1.0, true));
        },
    );
}

/// Shows `target` fully at once, ending any fade.
pub(super) fn opaque(target: &Fade) {
    target.alpha(1.0, false);
}
