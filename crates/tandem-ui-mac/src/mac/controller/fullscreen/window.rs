//! Whole screen: View → Enter Whole Screen, ⌃⌘⇧F.
//!
//! macOS full screen keeps a window below a camera notch and leaves a black
//! strip beside it. Whole screen covers the whole display instead: the window
//! goes borderless and covers its screen on the current Space, the way a
//! fullscreen page does, with the Dock hidden and the menu bar shown from the
//! top edge. It has no title bar, so ⌃⌘⇧F, ⌃⌘F or the menu leave it. A page
//! that goes fullscreen inside it covers the window.

use super::*;

impl State {
    /// True while the window covers its screen in tandem's own fullscreen.
    pub(crate) fn window_fills_screen(&self) -> bool {
        self.fullscreen.window.is_some()
    }

    /// Enters or leaves whole screen. Does nothing while a page covers the
    /// screen on its own, Esc takes the page out first, or in macOS full screen.
    pub(crate) fn toggle_fill_screen(&mut self) {
        if self.fullscreen.window.is_some() {
            self.unfill_screen();
        } else if self.fullscreen.cover.is_none() && !self.window_native_fullscreen() {
            self.fill_screen();
        }
    }

    fn fill_screen(&mut self) {
        let Some(cover) = ScreenCover::take(self.mtm, &self.ui.window, Rect::default()) else {
            tracing::warn!("window is on no screen, so it stays as it is");
            return;
        };
        let generation = self.fullscreen.bump_window();
        cover.cover(self.mtm, &self.ui.window);
        let screen = cover.screen;
        self.fullscreen.window = Some(cover);
        // The title bar went, and its traffic lights with it.
        self.forget_lights();
        self.sync_toolbar_visible();
        self.resize_window(generation, screen, true);
        tracing::info!("window filled its screen");
    }

    fn unfill_screen(&mut self) {
        let Some(cover) = &self.fullscreen.window else {
            return;
        };
        let windowed = cover.windowed;
        // The Dock and menu bar come back while the window shrinks.
        cover.release(self.mtm);
        // A page fullscreen inside the window leaves with it.
        self.leave_fullscreen(LeaveReason::WindowLeft);
        let generation = self.fullscreen.bump_window();
        self.resize_window(generation, windowed, false);
        tracing::info!("window left its screen");
    }

    /// Moves the window to `frame`, growing it, or dipping it with Reduce
    /// Motion, then settles the window.
    fn resize_window(&self, generation: u64, frame: NSRect, entering: bool) {
        match motion_for(Stage::Screen, entering, reduce_motion()) {
            Motion::Grow { duration, ease } => {
                let done = self.after_window(generation, entering, None);
                grow(&self.ui.window, frame, duration, ease, done);
            }
            Motion::Dip { half } => {
                let done = self.after_window(generation, entering, Some(frame));
                let fade = Fade::Window(self.ui.window.clone());
                let current = Rc::clone(&self.fullscreen.window_generation);
                dip(fade, half, current, generation, done);
            }
        }
    }

    /// What runs when the window's motion ends: moves it to `frame` if given,
    /// gives a window that left the screen its title bar back, and lays the
    /// chrome out again.
    fn after_window(
        &self,
        generation: u64,
        entering: bool,
        frame: Option<NSRect>,
    ) -> impl Fn() + 'static {
        let weak = self.fullscreen.controller.clone();
        move || {
            let Some(controller) = weak.load() else {
                return;
            };
            if let Some(frame) = frame
                && let Some(window) = controller.with_state(|s| s.ui.window.clone())
            {
                // Outside the state, so the window's resize lays the chrome out.
                window.setFrame_display(frame, true);
            }
            controller.with_state(|s| {
                if !entering {
                    s.window_unfilled(generation);
                }
                s.render(0.0);
            });
        }
    }

    /// The window is back on its own frame: borderless no more.
    pub(super) fn window_unfilled(&mut self, generation: u64) {
        if self.fullscreen.window_generation.get() != generation {
            return;
        }
        if let Some(cover) = self.fullscreen.window.take() {
            cover.restore(self.mtm, &self.ui.window);
            // The title bar came back with new traffic lights.
            self.forget_lights();
        }
        self.sync_toolbar_visible();
    }
}
