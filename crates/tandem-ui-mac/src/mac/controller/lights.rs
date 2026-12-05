//! The window's traffic lights. They live in the sidebar, or at the left end
//! of the tab strip, so they slide in and out with it, over the same distance
//! and time, instead of popping.
//!
//! The lights only leave their place while a slide runs. Once a slide out ends
//! they are hidden and put back, so AppKit's own layout never finds them moved
//! and no invisible button waits where a click could land.

use std::cell::Cell;
use std::rc::Rc;

use objc2_app_kit::{NSAnimatablePropertyContainer, NSButton};

use super::*;

/// The three traffic lights, left to right.
const BUTTONS: [NSWindowButton; 3] = [
    NSWindowButton::CloseButton,
    NSWindowButton::MiniaturizeButton,
    NSWindowButton::ZoomButton,
];

/// Whether the traffic lights show, and where they rest.
#[derive(Debug, Default)]
pub(super) struct Lights {
    /// What the last render asked for. `None` before the first render.
    shown: Option<bool>,
    /// Resting origins, taken when they last slid out.
    home: Vec<NSPoint>,
    /// Bumped on every change, so a slide out that ends late leaves lights that
    /// came back alone.
    generation: Rc<Cell<u64>>,
}

impl State {
    /// Forgets what the lights showed, so the next render sets them afresh.
    /// The window made new ones when it got its title bar back.
    pub(super) fn forget_lights(&mut self) {
        self.lights.shown = None;
        self.lights.home.clear();
        let generation = self.lights.generation.get().wrapping_add(1);
        self.lights.generation.set(generation);
    }

    /// Shows or hides the traffic lights to match `chrome`, sliding them with the
    /// sidebar over `duration`.
    pub(super) fn sync_lights(&mut self, chrome: &ChromeLayout, duration: f64) {
        // In macOS full screen the layout leaves no room for the lights, but they
        // still show: macOS moves them into the title bar that slides down from
        // the top edge, and they are the way out.
        let want = chrome.traffic_lights || self.window_native_fullscreen();
        if self.lights.shown == Some(want) {
            return;
        }
        let first = self.lights.shown.is_none();
        self.lights.shown = Some(want);
        let generation = self.lights.generation.get().wrapping_add(1);
        self.lights.generation.set(generation);

        let buttons: Vec<Retained<NSButton>> = BUTTONS
            .iter()
            .filter_map(|b| self.ui.window.standardWindowButton(*b))
            .collect();
        // On the right, the lights stay at the top left instead of riding the sidebar.
        let riding = self.sidebar.side() != SidebarSide::Right;
        if first || duration <= 0.0 || !riding || self.window_fullscreen() {
            for b in &buttons {
                b.setHidden(!want);
            }
            return;
        }

        // The sidebar slides this far left to hide, or up for the strip. The
        // lights go with it.
        let (dx, dy) = if self.on_top() {
            let up = chrome.sidebar.height + layout::PEEK_HIDE_GAP;
            // SAFETY: reading the view hierarchy on the main thread.
            let flipped = buttons
                .first()
                .and_then(|b| unsafe { b.superview() })
                .is_some_and(|p| p.isFlipped());
            (0.0, if flipped { -up } else { up })
        } else {
            (-(chrome.sidebar.width + layout::PEEK_HIDE_GAP), 0.0)
        };
        let away = |home: &NSPoint| NSPoint::new(home.x + dx, home.y + dy);
        if want {
            if self.lights.home.len() != buttons.len() {
                self.lights.home = buttons.iter().map(|b| b.frame().origin).collect();
            }
            for (b, home) in buttons.iter().zip(&self.lights.home) {
                b.setFrameOrigin(away(home));
                b.setHidden(false);
            }
            let homes = self.lights.home.clone();
            animate(duration, || {
                for (b, home) in buttons.iter().zip(&homes) {
                    b.animator().setFrameOrigin(*home);
                }
            });
        } else {
            // A frame reads as where it is heading, so this is home even mid slide in.
            self.lights.home = buttons.iter().map(|b| b.frame().origin).collect();
            let homes = self.lights.home.clone();
            let done_homes = homes.clone();
            let current = Rc::clone(&self.lights.generation);
            let done_buttons = buttons.clone();
            // Leaving, so it eases in, as the sidebar does.
            animate_then(
                duration,
                Ease::In,
                || {
                    for (b, home) in buttons.iter().zip(&homes) {
                        b.animator().setFrameOrigin(away(home));
                    }
                },
                move || {
                    if current.get() != generation {
                        return;
                    }
                    for (b, home) in done_buttons.iter().zip(&done_homes) {
                        b.setHidden(true);
                        b.setFrameOrigin(*home);
                    }
                },
            );
        }
    }
}
