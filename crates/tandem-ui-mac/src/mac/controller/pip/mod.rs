//! Picture in picture: a tab's video in a small floating window.
//!
//! The tab's own page view moves into the window, and the page lifts its video
//! over the whole view, so the window shows only the video, with its sound. It
//! starts when the page asks, or when you leave a tab whose video plays with
//! sound, or leave tandem with it on screen (see [`away`]). Leaving a tab in a call
//! shows the window its page opens for it (see [`document`]), or its whole page, with
//! nothing lifted. It ends when you return to the tab, press the back button, close
//! the window, or the page leaves. While the page asked from the tab on screen, the
//! page sheet says the video plays in picture in picture. The rules live in
//! [`crate::model::pip`].

mod away;
mod document;
mod flight;
mod leave;
mod music;
mod others;
mod progress;
mod shell;
mod window;

use objc2::Message as _;
use objc2_app_kit::{NSApplication, NSScreen, NSTextAlignment};

use self::document::DocumentWindow;
use self::leave::Leaving;
use self::music::MusicPlayer;
use self::shell::Shell;
use self::window::PipWindow;
use super::*;
use crate::model::music_player::TrackAction;
use crate::model::pip::{
    Answer, Button, End, Kind, PLACEHOLDER, PictureInPicture, PipEvent, TabState, call_frame,
    window_frame,
};
use crate::tokens::pip::LETTERBOX;

/// The floating video, its window, and every tab's video.
pub(super) struct Pip {
    model: PictureInPicture,
    /// What the coordinator last heard floats here: the tab, and if it is a call.
    told: Option<(TabId, bool)>,
    /// Holds the floating tab's page view. Never open along with `document`.
    window: Option<PipWindow>,
    /// Holds the window the floating tab's page opened.
    document: Option<DocumentWindow>,
    /// Shows the floating tab's song. Never open along with the other two.
    music: Option<MusicPlayer>,
    /// The window on its way out, until it lands.
    leaving: Option<Leaving>,
    /// Counts ways out, so a late landing knows it was overtaken.
    generation: u64,
    /// Says the video plays in picture in picture, on the page sheet of the tab
    /// that asked while it shows.
    placeholder: Option<Retained<NSTextField>>,
    controller: Weak<ChromeController>,
}

impl Pip {
    /// True while the tab's page is in a call.
    pub(super) fn in_call(&self, tab: TabId) -> bool {
        self.model.in_call(tab)
    }

    /// The tab whose page floats now.
    pub(super) fn floating(&self) -> Option<TabId> {
        self.model.tab()
    }

    /// The floating window, whatever it holds.
    fn shell(&self) -> Option<&Shell> {
        let document = self.document.as_ref().map(|d| &d.shell);
        let music = self.music.as_ref().map(|m| &m.shell);
        document
            .or(music)
            .or(self.window.as_ref().map(|w| &w.shell))
    }

    fn shell_mut(&mut self) -> Option<&mut Shell> {
        let document = self.document.as_mut().map(|d| &mut d.shell);
        let music = self.music.as_mut().map(|m| &mut m.shell);
        document
            .or(music)
            .or(self.window.as_mut().map(|w| &mut w.shell))
    }

    /// Nothing floating, reporting the window's events to `controller`.
    pub(super) fn new(controller: &ChromeController) -> Self {
        Self {
            model: PictureInPicture::default(),
            told: None,
            window: None,
            document: None,
            music: None,
            leaving: None,
            generation: 0,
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
        self.pip.floating()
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
                    crate::mac::usage::feature_via(
                        tandem_telemetry::Feature::PipOpened,
                        tandem_telemetry::Via::Other,
                    );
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
        match event {
            PipEvent::Document(size) => return self.pip_document(tab, size),
            PipEvent::NoDocument => return self.pip_no_document(tab),
            _ => {}
        }
        let end = self.pip.model.report(tab, event);
        if let (PipEvent::Playing(playing), Some(window)) = (event, &self.pip.window)
            && self.pip.model.tab() == Some(tab)
        {
            window.shell.set_playing(playing);
        }
        if let Some(end) = end {
            self.pip_finish(tab, end);
        }
        self.pip_tell();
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
        self.pip_start(tab, view)
    }

    /// Floats what the model says of `tab`: its video or whole page, in `view`, or
    /// the window its page opens. Returns true if `view` stays awake for it.
    fn pip_start(&mut self, tab: TabId, view: &NSView) -> bool {
        match self.pip.model.floating().map(|f| f.kind) {
            Some(Kind::Document) => {
                self.pip_ask_document(tab, view);
                self.pip.document.is_some()
            }
            Some(Kind::Music) => {
                self.pip_music(tab);
                false
            }
            _ => {
                self.pip_float(tab, view);
                true
            }
        }
    }

    /// `tab` came on screen. Its floating video comes back to its page.
    pub(super) fn pip_on_shown(&mut self, tab: TabId) {
        if let Some(end) = self.pip.model.shown(tab) {
            self.pip_finish(tab, end);
        }
    }

    /// The tab closed, unloaded or left for another window.
    pub(super) fn pip_forget(&mut self, tab: TabId) {
        self.pip_land_now();
        if let Some(end) = self.pip.model.forget(tab) {
            self.pip_finish(tab, end);
        }
    }

    /// The window is closing. Its floating video goes back to its page, paused.
    pub(super) fn pip_window_closing(&mut self) {
        self.pip_land_now();
        if let Some((f, why)) = self.pip.model.end(End::Closed) {
            self.pip_finish(f.tab, why);
        }
    }

    /// Shows the placeholder on the page sheet while the tab that asked shows and
    /// its video floats. Called from render.
    pub(super) fn sync_pip(&mut self) {
        self.pip_tell();
        let mounted = self.ui.mounted.as_ref().map(|m| m.0);
        // A page that opened its own window from a click stays on its sheet.
        let tucked = self.pip.document.as_ref().is_some_and(|w| w.has_page());
        let away = self.pip.model.floating().filter(|f| match f.kind {
            Kind::Video | Kind::Call => true,
            Kind::Document => tucked,
            Kind::Music => false,
        });
        let show = away.is_some() && away.map(|f| f.tab) == mounted;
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
        if let (ViewEvent::Resized, Some(bar)) = (&event, &self.pip.music) {
            bar.layout();
            return true;
        }
        let Some(window) = self.pip.shell_mut() else {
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
                let ((w, h), kind) = (window.size(), window.kind());
                let button = Button::at(kind, w, h, x, y);
                tracing::debug!(x, y, ?button, "picture in picture click");
                // Anywhere but a button drags the window.
                let Some(button) = button else {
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
            Button::Play if self.pip.music.is_some() => {
                self.content.control_track(tab, TrackAction::Toggle);
            }
            Button::Play => self.content.toggle_pip(tab),
            Button::Previous => self.content.control_track(tab, TrackAction::Previous),
            Button::Next => self.content.control_track(tab, TrackAction::Next),
            Button::Close => self.pip_close_now(End::Closed),
            Button::Back => {
                tracing::info!(%tab, "picture in picture back to its tab");
                if self.ui.mounted.as_ref().map(|m| m.0) == Some(tab) {
                    self.pip_close_now(End::Returned);
                } else if self.browser.activate(tab).is_ok() {
                    self.render(0.0);
                    // A window you opened from the page stays until you go back.
                    if self.pip.model.tab() == Some(tab) {
                        self.pip_close_now(End::Returned);
                    }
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

    /// Brings the floating video back to its page at once, still playing.
    pub(super) fn pip_return(&mut self) {
        self.pip_close_now(End::Returned);
        self.pip_land_now();
    }

    fn pip_close_now(&mut self, why: End) {
        if let Some((f, why)) = self.pip.model.end(why) {
            self.pip_finish(f.tab, why);
        }
    }

    /// Moves `view`, `tab`'s page view, into a new floating window.
    fn pip_float(&mut self, tab: TabId, view: &NSView) {
        self.pip_land_now();
        let Some(f) = self.pip.model.floating().filter(|f| f.tab == tab) else {
            return;
        };
        let Some(controller) = self.pip.controller.load() else {
            return;
        };
        let Some(visible) = self.pip_screen() else {
            tracing::warn!("no screen for picture in picture");
            return;
        };
        let frame = ns_rect(if f.kind.has_bar() {
            call_frame(visible, f.video)
        } else {
            window_frame(visible, f.video)
        });
        let window = PipWindow::open(
            self.mtm,
            view,
            frame,
            (f.video, f.kind),
            &self.pip_site(tab),
            handler(&controller),
        );
        self.pip.window = Some(window);
        self.content.show_scrollbars(tab, false);
        // A call shows its whole page, so nothing is lifted.
        if f.kind == Kind::Video {
            self.content.show_pip(tab, LETTERBOX.argb());
        }
        self.sync_pip();
        tracing::info!(%tab, origin = ?f.origin, kind = ?f.kind, "picture in picture started");
    }

    /// The part of the window's screen clear of the Dock and menu bar.
    fn pip_screen(&self) -> Option<Rect> {
        let screen = self.ui.window.screen();
        let v = screen
            .or_else(|| NSScreen::mainScreen(self.mtm))?
            .visibleFrame();
        let (at, size) = (v.origin, v.size);
        Some(Rect::new(at.x, at.y, size.width, size.height))
    }

    /// The name a call's bar shows: its page's host.
    fn pip_site(&self, tab: TabId) -> String {
        self.browser
            .tab(tab)
            .map(crate::model::Tab::host)
            .unwrap_or_default()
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
            sound: self
                .browser
                .tab(tab)
                .is_some_and(|t| t.audio.playing && !t.audio.muted),
        }
    }
}
