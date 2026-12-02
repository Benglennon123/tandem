//! Picture in picture: a tab's video in a small floating window.
//!
//! The tab's own page view moves into the window, and the page lifts its video
//! over the whole view, so the window shows only the video, with its sound. It
//! starts when the page asks, or when you leave a tab whose video plays with
//! sound. It ends when you return to the tab, press the back button, close the
//! window, or the page leaves. While the page asked from the tab on screen, the
//! page sheet says the video plays in picture in picture. The rules live in
//! [`crate::model::pip`].

mod window;

use objc2::Message as _;
use objc2_app_kit::{NSApplication, NSScreen, NSTextAlignment};

use self::window::PipWindow;
use super::*;
use crate::model::pip::{
    Answer, Button, End, PLACEHOLDER, PictureInPicture, PipEvent, TabState, window_frame,
};
use crate::tokens::pip::LETTERBOX;

/// The floating video, its window, and every tab's video.
pub(super) struct Pip {
    model: PictureInPicture,
    window: Option<PipWindow>,
    /// Says the video plays in picture in picture, on the page sheet of the tab
    /// that asked while it shows.
    placeholder: Option<Retained<NSTextField>>,
    controller: Weak<ChromeController>,
}

impl Pip {
    /// Nothing floating, reporting the window's events to `controller`.
    pub(super) fn new(controller: &ChromeController) -> Self {
        Self {
            model: PictureInPicture::default(),
            window: None,
            placeholder: None,
            controller: Weak::from(controller),
        }
    }
}

impl State {
    /// Turns automatic picture in picture on or off, from the settings.
    pub(crate) fn set_auto_pip(&mut self, on: bool) {
        tracing::info!(on, "automatic picture in picture");
        self.pip.model.set_auto(on);
    }

    /// The tab whose video floats now.
    pub(crate) fn pip_tab(&self) -> Option<TabId> {
        self.pip.model.tab()
    }

    /// A tab's page reported picture in picture news.
    pub(crate) fn picture_in_picture(&mut self, tab: TabId, event: PipEvent) {
        if let PipEvent::Request(video) = event {
            if self.holds_panel(tab) {
                // A panel keeps its page loaded already: its video plays on there.
                self.content.refuse_pip(tab);
                return;
            }
            let state = self.pip_state(tab);
            match self.pip.model.request(tab, video, state) {
                Answer::Refuse => {
                    tracing::info!(%tab, "picture in picture refused");
                    self.content.refuse_pip(tab);
                }
                Answer::Show { replaces } => {
                    if let Some(old) = replaces {
                        self.pip_finish(old.tab, End::Replaced);
                    }
                    if let Some(view) = self.mounted_page(tab) {
                        self.pip_float(tab, &view);
                    }
                }
            }
            return;
        }
        let end = self.pip.model.report(tab, event);
        if let (PipEvent::Playing(playing), Some(window)) = (event, &self.pip.window)
            && self.pip.model.tab() == Some(tab)
        {
            window.set_playing(playing);
        }
        if let Some(end) = end {
            self.pip_finish(tab, end);
        }
    }

    /// The showing tab `tab` is leaving the screen with its `view`. Returns true if
    /// its video floats instead, so the page stays awake.
    pub(super) fn pip_on_leave(&mut self, tab: TabId, view: &NSView) -> bool {
        if self.browser.tab(tab).is_none() || !self.tab_views.contains(tab) {
            return false;
        }
        let state = TabState {
            shown: false,
            ..self.pip_state(tab)
        };
        let Some(replaces) = self.pip.model.left(tab, state) else {
            return false;
        };
        if let Some(old) = replaces {
            self.pip_finish(old.tab, End::Replaced);
        }
        self.pip_float(tab, view);
        true
    }

    /// `tab` came on screen. Its floating video comes back to its page.
    pub(super) fn pip_on_shown(&mut self, tab: TabId) {
        if let Some(end) = self.pip.model.shown(tab) {
            self.pip_finish(tab, end);
        }
    }

    /// The tab closed, unloaded or left for another window.
    pub(super) fn pip_forget(&mut self, tab: TabId) {
        if let Some(end) = self.pip.model.forget(tab) {
            self.pip_finish(tab, end);
        }
    }

    /// The window is closing. Its floating video goes back to its page, paused.
    pub(super) fn pip_window_closing(&mut self) {
        if let Some((f, why)) = self.pip.model.end(End::Closed) {
            self.pip_finish(f.tab, why);
        }
    }

    /// Shows the placeholder on the page sheet while the tab that asked shows and
    /// its video floats. Called from render.
    pub(super) fn sync_pip(&mut self) {
        let mounted = self.ui.mounted.as_ref().map(|m| m.0);
        let show = self.pip.model.tab().is_some() && self.pip.model.tab() == mounted;
        match (show, &self.pip.placeholder) {
            (true, None) => {
                let note = label(self.mtm, PLACEHOLDER, text::BODY, Face::Ui, Color::Ink2);
                note.setAlignment(NSTextAlignment::Center);
                let bounds = self.ui.clip.bounds();
                let height = text::BODY.line;
                note.setFrame(NSRect::new(
                    NSPoint::new(0.0, (bounds.size.height - height) / 2.0),
                    NSSize::new(bounds.size.width, height),
                ));
                note.setAutoresizingMask(
                    NSAutoresizingMaskOptions::ViewWidthSizable
                        | NSAutoresizingMaskOptions::ViewMinYMargin
                        | NSAutoresizingMaskOptions::ViewMaxYMargin,
                );
                self.ui.clip.addSubview(&note);
                self.pip.placeholder = Some(note);
            }
            (false, Some(_)) => {
                if let Some(note) = self.pip.placeholder.take() {
                    note.removeFromSuperview();
                }
            }
            _ => {}
        }
    }

    /// An event from the floating window.
    pub(super) fn pip_event(&mut self, event: ViewEvent) -> bool {
        let Some(window) = self.pip.window.as_mut() else {
            return false;
        };
        match event {
            ViewEvent::Resized => {
                window.layout();
                true
            }
            ViewEvent::Pointer {
                kind: Pointer::Moved,
                ..
            } => {
                window.show_controls(true);
                true
            }
            ViewEvent::Pointer {
                kind: Pointer::Exited,
                ..
            } => {
                window.show_controls(false);
                true
            }
            ViewEvent::Pointer {
                kind: Pointer::Down,
                x,
                y,
                ..
            } => {
                window.show_controls(true);
                let (w, h) = window.size();
                // Anywhere but a button drags the window.
                let Some(button) = Button::at(w, h, x, y) else {
                    return false;
                };
                self.pip_button(button);
                true
            }
            _ => true,
        }
    }

    fn pip_button(&mut self, button: Button) {
        let Some(tab) = self.pip.model.tab() else {
            return;
        };
        match button {
            Button::Play => self.content.toggle_pip(tab),
            Button::Close => self.pip_close_now(End::Closed),
            Button::Back => {
                tracing::info!(%tab, "picture in picture back to its tab");
                if self.ui.mounted.as_ref().map(|m| m.0) == Some(tab) {
                    self.pip_close_now(End::Returned);
                } else if self.browser.activate(tab).is_ok() {
                    self.render(0.0);
                } else {
                    self.pip_close_now(End::Returned);
                }
                let window = self.ui.window.clone();
                let mtm = self.mtm;
                // Outside the state: the window becoming key calls back into it.
                crate::mac::main_queue::ticket(move |()| {
                    NSApplication::sharedApplication(mtm).activate();
                    window.makeKeyAndOrderFront(None);
                })
                .complete(());
            }
        }
    }

    /// Brings the floating video back to its page, still playing.
    pub(super) fn pip_return(&mut self) {
        self.pip_close_now(End::Returned);
    }

    fn pip_close_now(&mut self, why: End) {
        if let Some((f, why)) = self.pip.model.end(why) {
            self.pip_finish(f.tab, why);
        }
    }

    /// Puts the floating video back in its page, and the page view where it belongs.
    fn pip_finish(&mut self, tab: TabId, why: End) {
        tracing::info!(%tab, ?why, "picture in picture ended");
        if why.tells_page() {
            self.content.leave_pip(tab, why.pauses());
        }
        let Some(window) = self.pip.window.take() else {
            return;
        };
        let page = window.close();
        if why == End::TabGone {
            return;
        }
        match self.ui.mounted.as_ref() {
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
            }
            _ => {
                // Off screen now, like any tab you left.
                self.content.tab_hidden(tab);
                if self.tab_views.contains(tab) {
                    self.idle.hidden(tab, Instant::now());
                }
            }
        }
        self.sync_pip();
    }

    /// Moves `view`, `tab`'s page view, into a new floating window.
    fn pip_float(&mut self, tab: TabId, view: &NSView) {
        let Some(f) = self.pip.model.floating().filter(|f| f.tab == tab) else {
            return;
        };
        let Some(controller) = self.pip.controller.load() else {
            return;
        };
        let screen = self
            .ui
            .window
            .screen()
            .or_else(|| NSScreen::mainScreen(self.mtm));
        let Some(screen) = screen else {
            tracing::warn!("no screen for picture in picture");
            return;
        };
        let v = screen.visibleFrame();
        let visible = Rect::new(v.origin.x, v.origin.y, v.size.width, v.size.height);
        let frame = ns_rect(window_frame(visible, f.video));
        let window = PipWindow::open(self.mtm, view, frame, f.video, handler(&controller));
        self.pip.window = Some(window);
        self.content.show_pip(tab, LETTERBOX.argb());
        self.sync_pip();
        tracing::info!(%tab, origin = ?f.origin, "picture in picture started");
    }

    /// The showing tab's page view, if it is `tab`'s and sits on its sheet.
    fn mounted_page(&self, tab: TabId) -> Option<Retained<NSView>> {
        self.ui
            .mounted
            .as_ref()
            .filter(|(id, _)| *id == tab)
            .map(|(_, v)| v.retain())
    }

    /// What the model needs to know about `tab`.
    fn pip_state(&self, tab: TabId) -> TabState {
        let agent = self
            .browser
            .tab(tab)
            .and_then(|t| t.agent.as_ref())
            .is_some_and(|a| !a.done);
        TabState {
            agent,
            shown: self.ui.mounted.as_ref().map(|m| m.0) == Some(tab),
            split: self.browser.split_of(tab).is_some() || self.is_split_mate(tab),
            fullscreen: self.fullscreen_tab() == Some(tab),
        }
    }
}
