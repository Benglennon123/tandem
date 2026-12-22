//! The music player: a floating window with a song's cover, its name, its artist, its
//! controls and how far it is. The page stays in its tab. The rules and the layout are
//! [`crate::model::music_player`].

use objc2_foundation::{NSSize, NSString};

use super::progress::Progress;
use super::shell::Shell;
use super::*;
use crate::mac::picture::Picture;
use crate::mac::style::symbol_view;
use crate::model::music_player::{Track, cover_frame, line_frame, name_frames, player_frame};
use crate::tokens::pip::{COVER, MUSIC, MUSIC_MIN, MUSIC_MOST};
use crate::tokens::{Weight, radius, text};

/// The space AppKit leaves at the left of a label's text, taken off so the names line up
/// with the line under them.
const LABEL_PAD: f64 = 2.0;

/// The floating player.
pub(super) struct MusicPlayer {
    pub(super) shell: Shell,
    title: Retained<NSTextField>,
    artist: Retained<NSTextField>,
    /// The cover, over a note for a song that has none.
    cover: Retained<NSImageView>,
    progress: Progress,
}

impl MusicPlayer {
    fn open(
        mtm: MainThreadMarker,
        frame: NSRect,
        (track, cover): (&Track, Option<&[u8]>),
        handler: Handler,
    ) -> Self {
        let shell = Shell::new(mtm, frame, Kind::Music, "", handler);
        shell
            .panel
            .setContentMinSize(NSSize::new(MUSIC_MIN, MUSIC.1));
        shell
            .panel
            .setContentMaxSize(NSSize::new(MUSIC_MOST, MUSIC.1));
        let title = label(mtm, "", text::TITLE, Face::Ui, Color::Ink);
        let artist = label(mtm, "", text::BODY, Face::Ui, Color::Ink2);
        shell.overlay.addSubview(&title);
        shell.overlay.addSubview(&artist);

        let sleeve = Surface::decoration(mtm, Fill::Tag, radius::ROW);
        sleeve.setFrame(ns_rect(cover_frame()));
        if let Some(layer) = sleeve.layer() {
            layer.setMasksToBounds(true);
        }
        let whole = ns_rect(Rect::new(0.0, 0.0, COVER, COVER));
        let note = symbol_view(
            mtm,
            "music.note",
            text::HEADING.size,
            Weight::Regular,
            Color::Ink3,
        );
        note.setFrame(whole);
        let picture = NSImageView::initWithFrame(NSImageView::alloc(mtm), whole);
        picture.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        sleeve.addSubview(&note);
        sleeve.addSubview(&picture);
        // The buttons on the cover come in over it.
        shell.under_controls(&sleeve);

        let progress = Progress::new(mtm, &shell.overlay);
        let this = Self {
            shell,
            title,
            artist,
            cover: picture,
            progress,
        };
        this.show(track);
        this.show_cover(cover);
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
        self.progress.show(track.position, track.playing);
        self.layout();
    }

    /// Shows the cover in `png`, or the note.
    fn show_cover(&self, png: Option<&[u8]>) {
        self.cover
            .setImage(png.and_then(Picture::lazy_image).as_deref());
    }

    /// Lays the player out for its width.
    pub(super) fn layout(&self) {
        self.shell.layout();
        let (width, _) = self.shell.size();
        let has_artist = self.artist.stringValue().length() > 0;
        let [title, artist] = name_frames(width, has_artist);
        for (label, at) in [(&self.title, title), (&self.artist, artist)] {
            let at = Rect::new(at.x - LABEL_PAD, at.y, at.width + LABEL_PAD, at.height);
            label.setFrame(ns_rect(at));
        }
        self.progress.place(line_frame(width));
    }

    /// Fades the player out, then closes it.
    pub(super) fn leave(mut self) {
        let held = std::rc::Rc::new(std::cell::RefCell::new(None::<Self>));
        let on_done = std::rc::Rc::clone(&held);
        self.shell.fade_out(move || {
            if let Some(player) = on_done.take() {
                player.shell.close();
            }
        });
        held.replace(Some(self));
    }
}

impl State {
    /// `tab`'s page plays `track`, or its page went.
    pub(crate) fn set_tab_track(&mut self, tab: TabId, track: Option<Track>) {
        if let (Some(track), Some(player)) = (&track, &self.pip.music)
            && self.pip.model.tab() == Some(tab)
        {
            player.show(track);
            if track.cover.is_empty() {
                player.show_cover(None);
            }
        }
        if let Some(end) = self.pip.model.set_track(tab, track) {
            self.pip_finish(tab, end);
        }
    }

    /// The cover at `url` of the song `tab` plays came, or could not be had.
    pub(crate) fn set_tab_cover(&mut self, tab: TabId, url: &str, png: Option<Vec<u8>>) {
        if self.pip.model.set_cover(tab, url, png)
            && self.pip.model.tab() == Some(tab)
            && let Some(player) = &self.pip.music
        {
            player.show_cover(self.pip.model.cover(tab));
        }
    }

    /// Opens the player for the song the model says floats.
    pub(super) fn pip_music(&mut self, tab: TabId) {
        let (Some(track), Some(controller), Some(screen)) = (
            self.pip.model.track(tab),
            self.pip.controller.load(),
            self.pip_screen(),
        ) else {
            tracing::warn!(%tab, "no music player to show");
            self.pip.model.end(End::Closed);
            return;
        };
        let frame = ns_rect(player_frame(screen));
        let song = (track, self.pip.model.cover(tab));
        self.pip.music = Some(MusicPlayer::open(
            self.mtm,
            frame,
            song,
            handler(&controller),
        ));
        tracing::info!(%tab, "music player shown");
    }
}
