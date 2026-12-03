//! How the floating window leaves, and the page view's way home.
//!
//! Coming back to its tab, the window flies onto the page's sheet with the page
//! still in it, so the video grows into place. Only when it lands does the page
//! view move back to the sheet, at the same size, and the page drop its lifted
//! video. Closing it fades it. The choice is [`End::exit`].

use objc2_foundation::NSRect;

use super::window::PipWindow;
use super::*;
use crate::mac::style::reduce_motion;
use crate::model::pip::Exit;
use crate::tokens::motion::LAYOUT_MIN;

/// A window on its way out, holding its page until it lands.
pub(super) struct Leaving {
    window: PipWindow,
    tab: TabId,
    why: End,
    generation: u64,
}

impl State {
    /// Ends the floating video for `why`, and sends the window off the screen.
    pub(super) fn pip_finish(&mut self, tab: TabId, why: End) {
        tracing::info!(%tab, ?why, "picture in picture ended");
        self.pip_land_now();
        let Some(mut window) = self.pip.window.take() else {
            if why.tells_page() {
                self.content.leave_pip(tab, why.pauses());
            }
            return;
        };
        let home = self.pip_home(tab);
        self.pip.generation += 1;
        let generation = self.pip.generation;
        match why.exit(home.is_some(), reduce_motion()) {
            Exit::Cut => {
                self.pip_settle(window, tab, why);
                return;
            }
            Exit::Fly => {
                let to = home.unwrap_or_else(|| self.ui.clip.bounds());
                window.fly(to, LAYOUT_MIN, self.pip_on_landing(generation));
            }
            Exit::Fade => window.fade(self.pip_on_landing(generation)),
        }
        self.pip.leaving = Some(Leaving {
            window,
            tab,
            why,
            generation,
        });
        self.sync_pip();
    }

    /// Ends a window's way out at once, so its page is home before anything
    /// else moves it.
    pub(in crate::mac::controller) fn pip_land_now(&mut self) {
        if let Some(l) = self.pip.leaving.take() {
            self.pip_settle(l.window, l.tab, l.why);
        }
    }

    /// True while the floating window, on screen or leaving, holds `page`.
    pub(in crate::mac::controller) fn pip_holds(&self, page: &NSView) -> bool {
        self.pip.window.as_ref().is_some_and(|w| w.holds(page))
            || self
                .pip
                .leaving
                .as_ref()
                .is_some_and(|l| l.window.holds(page))
    }

    fn pip_landed(&mut self, generation: u64) {
        if self
            .pip
            .leaving
            .as_ref()
            .is_some_and(|l| l.generation == generation)
        {
            self.pip_land_now();
        }
    }

    /// What runs when the window's way out ends.
    fn pip_on_landing(&self, generation: u64) -> impl Fn() + 'static {
        let weak = self.pip.controller.clone();
        move || land(weak.clone(), generation)
    }

    /// Closes the window and puts its page view back where it belongs.
    fn pip_settle(&mut self, window: PipWindow, tab: TabId, why: End) {
        let page = window.close();
        if why == End::TabGone {
            return;
        }
        let shown = match self.ui.mounted.as_ref() {
            Some((id, view)) if *id == tab && std::ptr::eq(&**view, &*page) => {
                // SAFETY: reading the view hierarchy on the main thread.
                let home = unsafe { page.superview() }
                    .is_some_and(|p| std::ptr::eq(&*p, &**self.ui.clip as &NSView));
                if !home {
                    page.setFrame(self.ui.clip.bounds());
                    page.setAutoresizingMask(
                        NSAutoresizingMaskOptions::ViewWidthSizable
                            | NSAutoresizingMaskOptions::ViewHeightSizable,
                    );
                    self.ui.clip.addSubview(&page);
                }
                true
            }
            _ => {
                // Off screen now, like any tab you left.
                self.content.tab_hidden(tab);
                if self.tab_views.contains(tab) {
                    self.idle.hidden(tab, Instant::now());
                }
                false
            }
        };
        if why.tells_page() {
            self.content.leave_pip(tab, why.pauses());
        }
        if shown {
            // Focus follows the page back into the browser window.
            self.content.tab_shown(tab);
        }
        self.sync_pip();
    }

    /// Where `tab`'s page sits on screen, if it shows in a visible window.
    fn pip_home(&self, tab: TabId) -> Option<NSRect> {
        if self.ui.mounted.as_ref().map(|m| m.0) != Some(tab) {
            return None;
        }
        let window = &self.ui.window;
        if !window.isVisible() || window.isMiniaturized() {
            return None;
        }
        let clip: &NSView = &self.ui.clip;
        let on_window = clip.convertRect_toView(clip.bounds(), None);
        Some(window.convertRectToScreen(on_window))
    }
}

/// Lands the window's page. If the chrome is busy, tries again on the next turn
/// of the main queue, so a page never stays in a closed window.
fn land(weak: Weak<ChromeController>, generation: u64) {
    let Some(controller) = weak.load() else {
        return;
    };
    if controller
        .with_state(|s| s.pip_landed(generation))
        .is_none()
    {
        crate::mac::main_queue::ticket(move |()| land(weak, generation)).complete(());
    }
}
