//! Fullscreen. A page asked to fill the screen, as YouTube's fullscreen
//! button does, here. The whole window filling its screen in [`window`].
//!
//! The tab's view leaves the page sheet for the window's content, above the
//! sidebar and toolbar, and the window's toolbar hides. A window that is not in
//! native fullscreen then grows to cover its screen on the current Space, and
//! the page grows with it out of its sheet. It never goes into native
//! fullscreen, whose move to a new Space slides the whole screen sideways. A
//! window already in native fullscreen keeps its frame, and the page fades
//! over it. Leaving runs the same way back. If you leave native fullscreen
//! yourself, or switch tabs, the page is told to leave fullscreen too. The
//! rules live in [`crate::model::fullscreen`].

mod motion;
mod screen;
mod window;

use std::cell::Cell;
use std::rc::Rc;

use objc2_app_kit::NSAutoresizingMaskOptions;
use tandem_core::TabId;

use self::motion::{Fade, dip, grow, opaque};
use self::screen::ScreenCover;
use super::*;
use crate::mac::style::{ns_rect, reduce_motion};
use crate::model::fullscreen::motion::{Motion, cover_frame, leaving, motion as motion_for};
use crate::model::fullscreen::{LeaveReason, PageFullscreen, Stage, toolbar_visible};
use crate::model::layout::Rect;

/// A page in fullscreen, and the window state that comes and goes with it.
pub(super) struct Fullscreen {
    /// The page in fullscreen, if one is.
    page: Option<PageFullscreen>,
    /// The window as it was before it covered the screen. Kept until the
    /// window is back on its own frame, so it outlives `page` while leaving.
    cover: Option<ScreenCover>,
    /// The window as it was before it filled its screen in window fullscreen.
    window: Option<ScreenCover>,
    /// Bumped on every window fullscreen change, apart from the page's.
    window_generation: Rc<Cell<u64>>,
    /// True while the window's frame animates and the page follows it.
    following: bool,
    /// Bumped on every change, so a motion that ends late does nothing.
    generation: Rc<Cell<u64>>,
    controller: Weak<ChromeController>,
}

impl Fullscreen {
    /// No page in fullscreen, reporting the end of each motion to `controller`.
    pub(super) fn new(controller: &ChromeController) -> Self {
        Self {
            page: None,
            cover: None,
            window: None,
            window_generation: Rc::new(Cell::new(0)),
            following: false,
            generation: Rc::new(Cell::new(0)),
            controller: Weak::from(controller),
        }
    }

    fn bump(&self) -> u64 {
        let generation = self.generation.get().wrapping_add(1);
        self.generation.set(generation);
        generation
    }

    fn bump_window(&self) -> u64 {
        let generation = self.window_generation.get().wrapping_add(1);
        self.window_generation.set(generation);
        generation
    }
}

impl State {
    /// The tab whose page fills the window in HTML fullscreen.
    pub(super) fn fullscreen_tab(&self) -> Option<TabId> {
        self.fullscreen.page.map(|f| f.tab)
    }

    /// The page in `tab` entered or left HTML fullscreen.
    pub(crate) fn set_tab_fullscreen(&mut self, tab: TabId, on: bool) {
        if on && self.holds_panel(tab) {
            // A web panel is too small a stage. Its video plays where it is.
            self.content.exit_fullscreen(tab);
            return;
        }
        if on && self.pip_tab() == Some(tab) {
            // The video comes back from its window to go fullscreen.
            self.pip_return();
        }
        if on {
            // A window still flying home hands its page back first.
            self.pip_land_now();
            self.enter_fullscreen(tab);
        } else if self.fullscreen_tab() == Some(tab) {
            self.leave_fullscreen(LeaveReason::Page);
        }
    }

    /// The window left native fullscreen. If a page was still fullscreen in
    /// it, you left it from the window, so the page has to follow.
    pub(super) fn window_left_fullscreen(&mut self) {
        self.leave_fullscreen(LeaveReason::WindowLeft);
    }

    /// The window is closing. Gives the screen back at once, even mid motion.
    pub(super) fn window_closing(&mut self) {
        self.leave_fullscreen(LeaveReason::WindowClosed);
        if self.fullscreen.cover.is_some() {
            let generation = self.fullscreen.bump();
            self.fullscreen_left(generation);
        }
        if self.fullscreen.window.is_some() {
            let generation = self.fullscreen.bump_window();
            self.window_unfilled(generation);
        }
    }

    /// Ends fullscreen when its tab is no longer the one showing. Called from render.
    pub(super) fn sync_fullscreen(&mut self) {
        let Some(f) = self.fullscreen.page else {
            return;
        };
        if self.browser.active_tab().map(|t| t.id) != Some(f.tab) {
            self.leave_fullscreen(LeaveReason::TabHidden);
        }
    }

    /// The window resized. While it grows to the screen or back, the page
    /// moves with it, from its sheet to the whole screen.
    pub(super) fn follow_fullscreen(&self) {
        if !self.fullscreen.following {
            return;
        }
        let (Some(cover), Some(view)) = (&self.fullscreen.cover, self.page_on_root()) else {
            return;
        };
        let (windowed, screen) = cover.sizes();
        let now = self.ui.root.bounds().size;
        let frame = cover_frame(cover.sheet, windowed, screen, (now.width, now.height));
        view.setFrame(ns_rect(frame));
    }

    fn enter_fullscreen(&mut self, tab: TabId) {
        if self.fullscreen.page.is_some() {
            return;
        }
        let Some(view) = self.mounted_view(tab) else {
            // Only the showing tab may go fullscreen. Tell a hidden one to stop.
            self.content.exit_fullscreen(tab);
            return;
        };
        let mut f = PageFullscreen::enter(tab, self.window_fullscreen());
        let generation = self.fullscreen.bump();
        // A window still shrinking back from the screen keeps what it noted.
        if f.stage == Stage::Screen && self.fullscreen.cover.is_none() {
            let sheet = self.frame_on_root(&view);
            self.fullscreen.cover = ScreenCover::take(self.mtm, &self.ui.window, sheet);
            if self.fullscreen.cover.is_none() {
                tracing::warn!("window is on no screen, so the page covers the window");
                f.stage = Stage::InWindow;
            }
        }
        self.fullscreen.page = Some(f);
        self.sync_toolbar_visible();
        let motion = motion_for(f.stage, true, reduce_motion());
        let screen = self.fullscreen.cover.as_ref().map(|c| c.screen);
        match (screen, motion) {
            (Some(screen), motion) => {
                // The page leaves its sheet for the window's content, in place.
                if self.page_on_root().is_none() {
                    let frame = self.frame_on_root(&view);
                    self.lift_page(&view, ns_rect(frame), false);
                }
                opaque(&Fade::Page(view.clone()));
                if let Some(cover) = &self.fullscreen.cover {
                    cover.cover(self.mtm, &self.ui.window);
                }
                if let Motion::Grow { duration, ease } = motion {
                    self.fullscreen.following = true;
                    let done = self.after(generation, true, None);
                    grow(&self.ui.window, screen, duration, ease, done);
                } else if let Motion::Dip { half } = motion {
                    let done = self.after(generation, true, Some(screen));
                    let fade = Fade::Window(self.ui.window.clone());
                    dip(fade, half, self.generation(), generation, done);
                }
            }
            (None, Motion::Dip { half }) => {
                let done = self.after(generation, true, None);
                dip(
                    Fade::Page(view.clone()),
                    half,
                    self.generation(),
                    generation,
                    done,
                );
            }
            (None, Motion::Grow { .. }) => self.fullscreen_entered(generation),
        }
        // Gives the page focus back, so its keys and Esc reach it.
        self.content.tab_shown(tab);
        tracing::info!(%tab, stage = ?f.stage, "page entered fullscreen");
    }

    /// Takes the page out of fullscreen, back onto its sheet, and the window
    /// back to its own frame if it covered the screen.
    fn leave_fullscreen(&mut self, why: LeaveReason) {
        let Some(f) = self.fullscreen.page.filter(|f| f.leaves_for(why)) else {
            return;
        };
        self.fullscreen.page = None;
        if PageFullscreen::tells_page(why) {
            self.content.exit_fullscreen(f.tab);
        }
        let generation = self.fullscreen.bump();
        let page = self.page_on_root();
        let motion = leaving(f.stage, why, reduce_motion());
        let windowed = self.fullscreen.cover.as_ref().map(|c| c.windowed);
        if motion.is_some()
            && let Some(cover) = &self.fullscreen.cover
        {
            // The Dock and menu bar come back while the window shrinks.
            cover.release(self.mtm);
        }
        match (windowed, motion, page) {
            (Some(windowed), Some(Motion::Grow { duration, ease }), _) => {
                self.fullscreen.following = true;
                let done = self.after(generation, false, None);
                grow(&self.ui.window, windowed, duration, ease, done);
            }
            (Some(windowed), Some(Motion::Dip { half }), _) => {
                let done = self.after(generation, false, Some(windowed));
                let fade = Fade::Window(self.ui.window.clone());
                dip(fade, half, self.generation(), generation, done);
            }
            (None, Some(Motion::Dip { half }), Some(page)) => {
                let done = self.after(generation, false, None);
                dip(Fade::Page(page), half, self.generation(), generation, done);
            }
            (_, _, page) => {
                // At once: end any fade, so nothing is left see-through.
                opaque(&Fade::Window(self.ui.window.clone()));
                if let Some(page) = page {
                    opaque(&Fade::Page(page));
                }
                self.fullscreen_left(generation);
            }
        }
        tracing::info!(tab = %f.tab, ?why, "page left fullscreen");
    }

    /// The page reached fullscreen: it covers the window's content, and grows
    /// with it from now on.
    fn fullscreen_entered(&mut self, generation: u64) {
        if self.fullscreen.generation.get() != generation {
            return;
        }
        self.fullscreen.following = false;
        let Some(f) = self.fullscreen.page else {
            return;
        };
        let Some(view) = self.mounted_view(f.tab) else {
            return;
        };
        self.lift_page(&view, self.ui.root.bounds(), true);
        self.content.tab_shown(f.tab);
    }

    /// The page is out of fullscreen: back on its sheet, with the window as it
    /// was before.
    fn fullscreen_left(&mut self, generation: u64) {
        if self.fullscreen.generation.get() != generation {
            return;
        }
        self.fullscreen.following = false;
        if let Some(cover) = self.fullscreen.cover.take() {
            cover.restore(self.mtm, &self.ui.window);
            // The title bar came back with new traffic lights.
            self.forget_lights();
        }
        if let (Some(view), Some((tab, _))) = (self.page_on_root(), &self.ui.mounted) {
            let tab = *tab;
            view.removeFromSuperview();
            view.setFrame(self.ui.clip.bounds());
            view.setAutoresizingMask(sizable());
            self.ui.clip.addSubview(&view);
            self.content.tab_shown(tab);
        }
        self.sync_toolbar_visible();
    }

    /// What runs when a motion ends, or halfway through a dip: moves the
    /// window to `frame` if given, then settles the page and lays the chrome
    /// out again.
    fn after(&self, generation: u64, entering: bool, frame: Option<NSRect>) -> impl Fn() + 'static {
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
                if entering {
                    s.fullscreen_entered(generation);
                } else {
                    s.fullscreen_left(generation);
                }
                s.render(0.0);
            });
        }
    }

    fn generation(&self) -> Rc<Cell<u64>> {
        Rc::clone(&self.fullscreen.generation)
    }

    /// Puts the page on the window's content view at `frame`, above
    /// everything. `sizable` makes it grow with the window.
    fn lift_page(&self, view: &NSView, frame: NSRect, sizable_page: bool) {
        if self.page_on_root().is_none() {
            view.removeFromSuperview();
            self.ui.root.addSubview(view);
        }
        view.setFrame(frame);
        view.setAutoresizingMask(if sizable_page {
            sizable()
        } else {
            NSAutoresizingMaskOptions::ViewNotSizable
        });
    }

    /// The showing tab's view, if it is `tab`'s.
    fn mounted_view(&self, tab: TabId) -> Option<Retained<NSView>> {
        self.ui
            .mounted
            .as_ref()
            .filter(|(id, _)| *id == tab)
            .map(|(_, v)| v.clone())
    }

    /// The showing tab's view, if it sits on the window's content view.
    fn page_on_root(&self) -> Option<Retained<NSView>> {
        let (_, view) = self.ui.mounted.as_ref()?;
        // SAFETY: reading the view hierarchy on the main thread.
        let parent = unsafe { view.superview() }?;
        let root: &NSView = &self.ui.root;
        std::ptr::eq(&*parent, root).then(|| view.clone())
    }

    /// Where `view` sits in the window's content view, top-left origin.
    fn frame_on_root(&self, view: &NSView) -> Rect {
        // SAFETY: reading the view hierarchy on the main thread.
        let parent = unsafe { view.superview() };
        let r = self
            .ui
            .root
            .convertRect_fromView(view.frame(), parent.as_deref());
        Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
    }

    /// Hides the window's toolbar while a page or the window is fullscreen. A visible
    /// toolbar stays pinned above the page as a gray bar.
    fn sync_toolbar_visible(&self) {
        if let Some(toolbar) = self.ui.window.toolbar() {
            toolbar.setVisible(toolbar_visible(
                self.fullscreen.page.as_ref(),
                self.window_fills_screen(),
            ));
        }
    }
}

/// Grows with its parent in both directions.
fn sizable() -> NSAutoresizingMaskOptions {
    NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable
}
