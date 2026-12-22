//! The music bar: a floating bar with a song's name, its artist and its controls. The
//! page stays in its tab. The rules and the layout are [`crate::model::music_bar`].

use objc2_foundation::{NSSize, NSString};

use super::shell::Shell;
use super::*;
use crate::mac::style::{place_label, text_width};
use crate::model::music_bar::{Track, bar_frame, text_spans};
use crate::tokens::pip::{BAR, MUSIC_MIN, MUSIC_MOST};

/// The floating bar.
pub(super) struct MusicBar {
    pub(super) shell: Shell,
    title: Retained<NSTextField>,
    artist: Retained<NSTextField>,
}

impl MusicBar {
    fn open(mtm: MainThreadMarker, frame: NSRect, track: &Track, handler: Handler) -> Self {
        let shell = Shell::new(mtm, frame, Kind::Music, "", handler);
        shell.panel.setContentMinSize(NSSize::new(MUSIC_MIN, BAR));
        shell.panel.setContentMaxSize(NSSize::new(MUSIC_MOST, BAR));
        let title = label(mtm, "", text::BODY, Face::Ui, Color::Ink);
        let artist = label(mtm, "", text::BODY, Face::Ui, Color::Ink2);
        shell.overlay.addSubview(&title);
        shell.overlay.addSubview(&artist);
        let this = Self {
            shell,
            title,
            artist,
        };
        this.show(track);
        this.shell.fade_in();
        this
    }

    /// Shows `track`, in place of the one before.
    fn show(&self, track: &Track) {
        self.title.setStringValue(&NSString::from_str(&track.title));
        self.artist
            .setStringValue(&NSString::from_str(&track.artist));
        self.shell.set_playing(track.playing);
        self.shell.set_usable(Button::Previous, track.previous);
        self.shell.set_usable(Button::Next, track.next);
        self.layout();
    }

    /// Lays the bar out for its width.
    pub(super) fn layout(&self) {
        self.shell.layout();
        let (width, height) = self.shell.size();
        let spans = text_spans(width, text_width(&self.title), text_width(&self.artist));
        for (label, (x, width)) in [&self.title, &self.artist].into_iter().zip(spans) {
            label.setHidden(width <= 0.0);
            place_label(label, x, width, height);
        }
    }

    /// Fades the bar out, then closes it.
    pub(super) fn leave(mut self) {
        let held = std::rc::Rc::new(std::cell::RefCell::new(None::<Self>));
        let on_done = std::rc::Rc::clone(&held);
        self.shell.fade_out(move || {
            if let Some(bar) = on_done.take() {
                bar.shell.close();
            }
        });
        held.replace(Some(self));
    }
}

impl State {
    /// `tab`'s page plays `track`, or its page went.
    pub(crate) fn set_tab_track(&mut self, tab: TabId, track: Option<Track>) {
        if let (Some(track), Some(bar)) = (&track, &self.pip.music)
            && self.pip.model.tab() == Some(tab)
        {
            bar.show(track);
        }
        if let Some(end) = self.pip.model.set_track(tab, track) {
            self.pip_finish(tab, end);
        }
    }

    /// Opens the bar for the song the model says floats.
    pub(super) fn pip_music(&mut self, tab: TabId) {
        let (Some(track), Some(controller), Some(screen)) = (
            self.pip.model.track(tab),
            self.pip.controller.load(),
            self.pip_screen(),
        ) else {
            tracing::warn!(%tab, "no music bar to show");
            self.pip.model.end(End::Closed);
            return;
        };
        let frame = ns_rect(bar_frame(screen));
        self.pip.music = Some(MusicBar::open(self.mtm, frame, track, handler(&controller)));
        tracing::info!(%tab, "music bar shown");
    }
}
