//! How the floating window leaves, and the page view's way home.
//!
//! Coming back to its tab, the page flies from the floating window onto its
//! sheet (see [`super::flight`]), so the video grows into place. When it lands
//! the page view moves back to the sheet, at the size it already has, and the
//! page drops its lifted video. Closing the window fades it. The choice is
//! [`End::exit`].

use objc2_foundation::NSRect;

use super::flight::Flight;
use super::window::PipWindow;
use super::*;
use crate::mac::style::reduce_motion;
use crate::model::pip::{Exit, Kind, VideoSize};
use crate::tokens::motion::LAYOUT_MIN;

/// A window on its way out, holding its page until it lands.
pub(super) struct Leaving {
    going: Going,
    tab: TabId,
    why: End,
    generation: u64,
}

/// What holds the page on its way.
enum Going {
    /// The floating window, fading out.
    Fading(PipWindow),
    /// The flight home.
    Flying(Flight),
}

impl Going {
    fn holds(&self, page: &NSView) -> bool {
        match self {
            Self::Fading(w) => w.holds(page),
            Self::Flying(f) => f.holds(page),
        }
    }

    /// Closes the window and hands the page view back.
    fn finish(self) -> Retained<NSView> {
        match self {
            Self::Fading(w) => w.close(),
            Self::Flying(f) => f.land(),
        }
    }
}

impl State {
    /// Ends the floating video for `why`, and sends the window off the screen.
    pub(super) fn pip_finish(&mut self, tab: TabId, why: End) {
        tracing::info!(%tab, ?why, "picture in picture ended");
        self.pip_land_now();
        if let Some(window) = self.pip.document.take() {
            self.pip_finish_document(window, tab, why);
            return;
        }
        if let Some(bar) = self.pip.music.take() {
            // The page never left its tab, and plays on.
            bar.leave();
            self.sync_pip();
            return;
        }
        let Some(mut window) = self.pip.window.take() else {
            if why.tells_page() {
                self.content.leave_pip(tab, why.pauses());
            }
            self.sync_pip();
            return;
        };
        let home = self.pip_home(tab);
        self.pip.generation += 1;
        let generation = self.pip.generation;
        let done = self.pip_on_landing(generation);
        let going = match (why.exit(home.is_some(), reduce_motion()), home) {
            (Exit::Cut, _) => {
                let page = window.close();
                self.pip_settle(page, tab, why);
                return;
            }
            (Exit::Fly, Some(home)) => {
                let from = window.shell.stage_on_screen();
                // A call's whole page grows onto the whole sheet.
                let video = match window.shell.kind() {
                    Kind::Video => window.video(),
                    Kind::Call | Kind::Document | Kind::Music => page_shape(home),
                };
                let flight = Flight::start(
                    self.mtm,
                    &window.page(),
                    from,
                    home,
                    video,
                    LAYOUT_MIN,
                    done,
                );
                // The page left it for the flight, so it closes empty.
                window.close();
                Going::Flying(flight)
            }
            (Exit::Fly | Exit::Fade, _) => {
                window.shell.fade_out(done);
                Going::Fading(window)
            }
        };
        self.pip.leaving = Some(Leaving {
            going,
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
            let page = l.going.finish();
            self.pip_settle(page, l.tab, l.why);
        }
    }

    /// True while the floating window, on screen or leaving, holds `page`.
    pub(in crate::mac::controller) fn pip_holds(&self, page: &NSView) -> bool {
        self.pip.window.as_ref().is_some_and(|w| w.holds(page))
            || self
                .pip
                .leaving
                .as_ref()
                .is_some_and(|l| l.going.holds(page))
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
    fn pip_settle(&mut self, page: Retained<NSView>, tab: TabId, why: End) {
        // Whatever ended it: a page that left by itself does not know its bars are
        // hidden, and a tab that moved to another window took its page along.
        self.content.show_scrollbars(tab, true);
        if why == End::TabGone {
            return;
        }
        let shown = self.pip_put_home(&page, tab);
        if why.tells_page() {
            self.content.leave_pip(tab, why.pauses());
        }
        if shown {
            // Focus follows the page back into the browser window.
            self.content.tab_shown(tab);
        }
        self.sync_pip();
    }

    /// Puts `tab`'s `page` back on its sheet if the tab shows, and tells it that it
    /// is off screen if not. Returns true if it shows.
    pub(super) fn pip_put_home(&mut self, page: &NSView, tab: TabId) -> bool {
        match self.ui.mounted.as_ref() {
            Some((id, view)) if *id == tab && std::ptr::eq(&**view, page) => {
                // SAFETY: reading the view hierarchy on the main thread.
                let home = unsafe { page.superview() }
                    .is_some_and(|p| std::ptr::eq(&*p, &**self.ui.clip as &NSView));
                if !home {
                    page.setFrame(self.ui.clip.bounds());
                    page.setAutoresizingMask(
                        NSAutoresizingMaskOptions::ViewWidthSizable
                            | NSAutoresizingMaskOptions::ViewHeightSizable,
                    );
                    self.ui.clip.addSubview(page);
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
        }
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

/// The shape of a page at `home`, as a video size.
fn page_shape(home: NSRect) -> VideoSize {
    let side = |v: f64| {
        // Clamped to a sane size first, so the cast neither truncates nor wraps.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let v = v.round().clamp(1.0, 16_384.0) as u32;
        v
    };
    VideoSize {
        width: side(home.size.width),
        height: side(home.size.height),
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
