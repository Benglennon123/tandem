//! Picture in picture: a tab's video in a small floating window.
//!
//! A page asks for it with `requestPictureInPicture()`, or it starts by itself when
//! you leave a tab whose video plays with sound, unless that is turned off in
//! settings. Leaving tandem for another app does the same for the tab on screen, and
//! coming back brings it home. Leaving a tab in a call, one using the camera, microphone or screen,
//! opens the window the page made for it, with the call's own buttons, as Chrome
//! does. A call whose page has no such window floats its whole page. A page may
//! also open its window itself, from a click, with
//! `documentPictureInPicture.requestWindow()`. One tab floats at a
//! time, across every browser window, and the latest wins. A floating call only
//! gives way to a page you ask yourself, so leaving a video never takes its mute
//! button away. The window closes, and the video goes
//! back to its page, when you return to its tab, press its back button, close it,
//! or the page leaves picture in picture. Closing it pauses the video.
//!
//! The window floats in the bottom right corner of the screen, at the video's
//! shape. Its buttons show while the pointer is over it. A call takes clicks and
//! keys, so its buttons sit in a bar over it instead. The AppKit side is
//! `mac::controller::pip`.

use std::collections::{HashMap, HashSet};

use tandem_core::TabId;

use super::layout::Rect;
use super::music_player::{self, Track};
use crate::tokens::pip::{
    BAR, BUTTON, CALL, CALL_MIN, CALL_MOST, MIN_WIDTH, MUSIC_CLOSE, MUSIC_CLOSE_SYMBOL, PAD, PLAY,
    PLAY_SYMBOL, SCREEN_INSET, SYMBOL, WIDTH,
};

/// Shown on the page sheet while its video floats.
pub const PLACEHOLDER: &str = "Playing in picture in picture";
/// The button that brings the video back to its tab.
pub const BACK_LABEL: &str = "Back to tab";
/// The button that closes the window and pauses the video.
pub const CLOSE_LABEL: &str = "Close";

/// What a page reported about picture in picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipEvent {
    /// The page asked to show its video, of this size.
    Request(VideoSize),
    /// The page left picture in picture, or its video is gone.
    Exit,
    /// The video an automatic picture in picture would show, if any.
    Video(Option<VideoSize>),
    /// The video in picture in picture started or stopped playing.
    Playing(bool),
    /// The page started or stopped using the camera, microphone or screen.
    Call(bool),
    /// The page has, or no longer has, its own way into picture in picture.
    Enters(bool),
    /// The page was asked to open its own window, and did not.
    NoDocument,
    /// The page opened a window of its own, of this size in points.
    Document(VideoSize),
    /// The window the page opened closed.
    DocumentClosed,
}

/// What floats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One video, lifted over the page.
    Video,
    /// A call: the whole page, as it lays out at the window's size.
    Call,
    /// The song a page plays with no video, in a small player. The page stays in its
    /// tab. See [`super::music_player`].
    Music,
    /// A window the page opened and filled itself, such as a call's with its mute,
    /// camera and share buttons. The tab's page stays in its tab.
    Document,
}

impl Kind {
    /// True when the content takes clicks and keys, so the buttons sit in a bar
    /// over it.
    #[must_use]
    pub fn has_bar(self) -> bool {
        matches!(self, Self::Call | Self::Document)
    }
}

/// The size a call's whole page opens at.
pub const CALL_SIZE: VideoSize = VideoSize {
    width: CALL.0,
    height: CALL.1,
};

/// A video's natural size, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoSize {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

impl VideoSize {
    /// Width over height, kept between a tall phone video and a wide film.
    #[must_use]
    pub fn aspect(self) -> f64 {
        (f64::from(self.width) / f64::from(self.height.max(1))).clamp(MIN_ASPECT, MAX_ASPECT)
    }
}

/// The tallest shape the window takes, width over height.
const MIN_ASPECT: f64 = 9.0 / 16.0;
/// The widest shape the window takes.
const MAX_ASPECT: f64 = 21.0 / 9.0;

/// How a picture in picture started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The page asked, from a click on its own button.
    Asked,
    /// You left a tab whose video played with sound.
    Auto,
    /// You left tandem for another app, with the tab on screen.
    Away,
}

/// Why a picture in picture ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Its tab is on screen again, or you pressed the back button. Keeps playing.
    Returned,
    /// You closed the window. The video pauses.
    Closed,
    /// The page left on its own, or loaded a new document.
    PageLeft,
    /// The tab closed, unloaded or moved to another window.
    TabGone,
    /// Another video took its place. It pauses, so two never play at once.
    Replaced,
}

impl End {
    /// True if the page has to be told. It already knows when it left itself, and a
    /// tab that is gone has no page to tell.
    #[must_use]
    pub fn tells_page(self) -> bool {
        matches!(self, Self::Returned | Self::Closed | Self::Replaced)
    }

    /// True if the video pauses as it goes back to its page.
    #[must_use]
    pub fn pauses(self) -> bool {
        matches!(self, Self::Closed | Self::Replaced)
    }

    /// How the window leaves the screen. Coming back to a tab on screen, it flies
    /// onto the page's sheet, so the video lands where it plays on. Closing it, or
    /// coming back with nowhere to land, fades it. With Reduce Motion it fades
    /// rather than moves. Anything else ends it at once.
    #[must_use]
    pub fn exit(self, home_on_screen: bool, reduce_motion: bool) -> Exit {
        match self {
            Self::Returned if home_on_screen && !reduce_motion => Exit::Fly,
            Self::Returned | Self::Closed => Exit::Fade,
            Self::PageLeft | Self::TabGone | Self::Replaced => Exit::Cut,
        }
    }
}

/// How the floating window leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    /// It moves and grows onto the page's sheet, then hands the page back.
    Fly,
    /// It fades out, then hands the page back.
    Fade,
    /// It closes at once.
    Cut,
}

/// A video floating now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Floating {
    /// Its tab.
    pub tab: TabId,
    /// A video or a whole call.
    pub kind: Kind,
    /// How it started.
    pub origin: Origin,
    /// The video's size, for the window's shape.
    pub video: VideoSize,
    /// Whether it plays, for the play button.
    pub playing: bool,
    /// The page was asked for its own window, which has not come yet.
    pub waiting: bool,
    /// Its tab is in a call. Muting a call's own window does not end this, as a
    /// page that is muted looks the same as one that hung up.
    pub call: bool,
}

/// What the chrome knows about a tab when it decides.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TabState {
    /// An agent holds the tab. Its page is the agent's, so it never floats.
    pub agent: bool,
    /// The tab shows now in the window's content area.
    pub shown: bool,
    /// The tab shows in a split, beside the active tab.
    pub split: bool,
    /// The tab's page is in HTML fullscreen.
    pub fullscreen: bool,
    /// The tab plays sound you can hear.
    pub sound: bool,
}

/// The answer to a page's request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Float the video. End the one in `replaces` first, if any.
    Show {
        /// The video floating before, which this one replaces.
        replaces: Option<Floating>,
    },
    /// Turn the page down.
    Refuse,
}

/// The answer to a window a page opened itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentAnswer {
    /// Put it in a new floating window. End the one in `replaces` first, if any.
    Show {
        /// What floated before.
        replaces: Option<Floating>,
    },
    /// Put it in the window already open for this tab.
    Fill,
    /// Close it.
    Refuse,
}

/// Every tab's video, and the one floating.
#[derive(Debug, Clone, Default)]
pub struct PictureInPicture {
    /// The video each tab would float if you left it.
    videos: HashMap<TabId, VideoSize>,
    /// The song each tab plays, if its page tells.
    tracks: HashMap<TabId, Track>,
    /// The last cover fetched for each tab's songs, as PNG bytes.
    covers: HashMap<TabId, Vec<u8>>,
    /// The tabs in a call. Each floats its whole page if you leave it.
    calls: HashSet<TabId>,
    /// The tabs whose page opens its own window when asked.
    enters: HashSet<TabId>,
    /// The tabs asked for their window that stopped waiting for it. It is closed
    /// if it still comes.
    late: HashSet<TabId>,
    floating: Option<Floating>,
    /// Automatic picture in picture is off.
    auto_off: bool,
    /// Another browser window floats a call.
    call_elsewhere: bool,
}

impl PictureInPicture {
    /// The video floating now.
    #[must_use]
    pub fn floating(&self) -> Option<Floating> {
        self.floating
    }

    /// The tab whose video floats now.
    #[must_use]
    pub fn tab(&self) -> Option<TabId> {
        self.floating.map(|f| f.tab)
    }

    /// Turns automatic picture in picture on or off.
    pub fn set_auto(&mut self, on: bool) {
        self.auto_off = !on;
    }

    /// Whether automatic picture in picture is on.
    #[must_use]
    pub fn auto(&self) -> bool {
        !self.auto_off
    }

    /// Says whether another browser window floats a call.
    pub fn set_call_elsewhere(&mut self, call: bool) {
        self.call_elsewhere = call;
    }

    /// True while the tab's page uses the camera, microphone or screen: a call.
    #[must_use]
    pub fn in_call(&self, tab: TabId) -> bool {
        self.calls.contains(&tab)
    }

    /// The song `tab` plays.
    #[must_use]
    pub fn track(&self, tab: TabId) -> Option<&Track> {
        self.tracks.get(&tab)
    }

    /// The cover of the song `tab` plays, as PNG bytes. While a new song's cover is on
    /// its way this is the one before, so the player does not blink.
    #[must_use]
    pub fn cover(&self, tab: TabId) -> Option<&[u8]> {
        self.track(tab).filter(|t| !t.cover.is_empty())?;
        self.covers.get(&tab).map(Vec::as_slice)
    }

    /// The cover at `url` came, or could not be had. Returns false for a song that is
    /// no longer the one `tab` plays.
    pub fn set_cover(&mut self, tab: TabId, url: &str, png: Option<Vec<u8>>) -> bool {
        if self.track(tab).is_none_or(|t| t.cover != url) {
            return false;
        }
        match png {
            Some(png) => self.covers.insert(tab, png),
            None => self.covers.remove(&tab),
        };
        true
    }

    /// A page told what it plays, or went. Returns how the music player ends, if this
    /// ends it.
    pub fn set_track(&mut self, tab: TabId, track: Option<Track>) -> Option<End> {
        if let Some(track) = track {
            self.tracks.insert(tab, track);
            return None;
        }
        self.tracks.remove(&tab);
        self.covers.remove(&tab);
        self.floating.filter(|f| f.kind == Kind::Music)?;
        self.end_if(tab, End::PageLeft)
    }

    /// A page reported its video or its state. Returns how the floating video ends,
    /// if this ends it.
    pub fn report(&mut self, tab: TabId, event: PipEvent) -> Option<End> {
        match event {
            PipEvent::Video(Some(video)) => {
                self.videos.insert(tab, video);
                None
            }
            PipEvent::Video(None) => {
                self.videos.remove(&tab);
                None
            }
            PipEvent::Playing(playing) => {
                if let Some(f) = self.floating.as_mut().filter(|f| f.tab == tab) {
                    f.playing = playing;
                }
                None
            }
            PipEvent::Call(true) => {
                self.calls.insert(tab);
                if let Some(f) = self.floating.as_mut().filter(|f| f.tab == tab) {
                    f.call = true;
                }
                None
            }
            PipEvent::Call(false) => {
                self.calls.remove(&tab);
                if let Some(f) = self.floating.as_mut()
                    && f.tab == tab
                    && f.kind == Kind::Video
                {
                    f.call = false;
                }
                let call = self.floating.is_some_and(|f| f.kind == Kind::Call);
                if call {
                    self.end_if(tab, End::PageLeft)
                } else {
                    None
                }
            }
            PipEvent::Enters(true) => {
                self.enters.insert(tab);
                None
            }
            PipEvent::Enters(false) => {
                self.enters.remove(&tab);
                None
            }
            PipEvent::DocumentClosed => {
                let document = self.floating.is_some_and(|f| f.kind == Kind::Document);
                if document {
                    self.end_if(tab, End::PageLeft)
                } else {
                    None
                }
            }
            PipEvent::Exit if self.floating.is_some_and(|f| f.kind != Kind::Video) => None,
            PipEvent::Exit => self.end_if(tab, End::PageLeft),
            // Answered with `request`, `document` and `no_document`.
            PipEvent::Request(_) | PipEvent::Document(_) | PipEvent::NoDocument => None,
        }
    }

    /// A page asked to float its video. Only the tab on screen may, as Chrome
    /// asks for a click first, and never an agent's tab or a page in fullscreen.
    pub fn request(&mut self, tab: TabId, video: VideoSize, state: TabState) -> Answer {
        if state.agent || !state.shown || state.split || state.fullscreen {
            return Answer::Refuse;
        }
        let replaces = self.start(tab, Kind::Video, Origin::Asked, video);
        Answer::Show { replaces }
    }

    /// A page opened a window of its own, of `size`: from a click in the tab on
    /// screen, or because it was asked as you left it. Never for an agent's tab.
    pub fn document(&mut self, tab: TabId, size: VideoSize, state: TabState) -> DocumentAnswer {
        if self.late.remove(&tab) || state.agent {
            return DocumentAnswer::Refuse;
        }
        if let Some(f) = self
            .floating
            .as_mut()
            .filter(|f| f.tab == tab && f.kind == Kind::Document)
        {
            f.video = size;
            f.waiting = false;
            return DocumentAnswer::Fill;
        }
        if !state.shown {
            return DocumentAnswer::Refuse;
        }
        let replaces = self.start(tab, Kind::Document, Origin::Asked, size);
        DocumentAnswer::Show { replaces }
    }

    /// The page was asked for its own window and opened none. Returns true if its
    /// whole page floats instead.
    pub fn no_document(&mut self, tab: TabId) -> bool {
        self.late.remove(&tab);
        let Some(f) = self.floating.as_mut().filter(|f| f.tab == tab && f.waiting) else {
            return false;
        };
        f.kind = Kind::Call;
        f.video = CALL_SIZE;
        f.waiting = false;
        true
    }

    /// You left `tab` for another. Returns the floating video it replaces, as
    /// `Some(old)`, when the tab starts floating, and `None` when it does not.
    /// `Some(None)` means it floats and nothing was floating before. A call
    /// floats ahead of any video: the window its page opens, which the chrome now
    /// asks for, or its whole page if it has none. A tab that plays a song and no video
    /// shows the music player. A call floating already stays, in this browser window
    /// or another.
    pub fn left(&mut self, tab: TabId, state: TabState) -> Option<Option<Floating>> {
        self.leave(tab, state, Origin::Auto)
    }

    /// You left tandem for another app with `tab` on screen. Returns true if it
    /// starts floating, by the rules of [`Self::left`]. What floats already stays,
    /// as changing apps should not pause a video.
    pub fn left_app(&mut self, tab: TabId, state: TabState) -> bool {
        self.floating.is_none() && self.leave(tab, state, Origin::Away).is_some()
    }

    /// tandem is in front again with `tab` on screen. Ends what floated because you
    /// left the app. One you or the page asked for stays.
    pub fn back_in_app(&mut self, tab: TabId) -> Option<End> {
        self.floating.filter(|f| f.origin == Origin::Away)?;
        self.end_if(tab, End::Returned)
    }

    fn leave(&mut self, tab: TabId, state: TabState, origin: Origin) -> Option<Option<Floating>> {
        if self.auto_off || state.agent || state.split || state.fullscreen {
            return None;
        }
        if self.tab() == Some(tab) {
            return None;
        }
        if self.call_elsewhere || self.floating.is_some_and(|f| f.call) {
            return None;
        }
        if self.calls.contains(&tab) {
            let kind = if self.enters.contains(&tab) {
                Kind::Document
            } else {
                Kind::Call
            };
            return Some(self.start(tab, kind, origin, CALL_SIZE));
        }
        if let Some(video) = self.videos.get(&tab).copied() {
            return Some(self.start(tab, Kind::Video, origin, video));
        }
        (state.sound && self.tracks.contains_key(&tab))
            .then(|| self.start(tab, Kind::Music, origin, CALL_SIZE))
    }

    /// `tab` came on screen. Its floating video comes back to it. A window you
    /// opened from the page stays, as in Chrome.
    pub fn shown(&mut self, tab: TabId) -> Option<End> {
        let stays = |f: Floating| f.kind == Kind::Document && f.origin == Origin::Asked;
        if self.floating.is_some_and(stays) {
            return None;
        }
        self.end_if(tab, End::Returned)
    }

    /// Ends the floating video for `why`, whatever its tab.
    pub fn end(&mut self, why: End) -> Option<(Floating, End)> {
        self.take().map(|f| (f, why))
    }

    /// The tab closed, unloaded or moved away. Forgets its video.
    pub fn forget(&mut self, tab: TabId) -> Option<End> {
        self.videos.remove(&tab);
        self.tracks.remove(&tab);
        self.calls.remove(&tab);
        self.enters.remove(&tab);
        let end = self.end_if(tab, End::TabGone);
        self.late.remove(&tab);
        end
    }

    fn start(
        &mut self,
        tab: TabId,
        kind: Kind,
        origin: Origin,
        video: VideoSize,
    ) -> Option<Floating> {
        // A tab's own video or page moves on. The window its page opened does not.
        let before = self
            .take()
            .filter(|f| f.tab != tab || f.kind == Kind::Document);
        self.late.remove(&tab);
        self.floating = Some(Floating {
            tab,
            kind,
            origin,
            video,
            playing: true,
            waiting: kind == Kind::Document && origin != Origin::Asked,
            call: self.calls.contains(&tab),
        });
        before
    }

    /// Takes what floats. A window still on its way is not wanted any more.
    fn take(&mut self) -> Option<Floating> {
        let floating = self.floating.take();
        if let Some(f) = floating.filter(|f| f.waiting) {
            self.late.insert(f.tab);
        }
        floating
    }

    fn end_if(&mut self, tab: TabId, why: End) -> Option<End> {
        if self.tab() != Some(tab) {
            return None;
        }
        self.take();
        Some(why)
    }
}

/// Where the video shows in a page of `width` by `height`: as large as fits,
/// centered, as the lifted video does with `object-fit: contain`.
#[must_use]
pub fn video_in(width: f64, height: f64, video: VideoSize) -> Rect {
    let aspect = video.aspect();
    let (w, h) = if width / height > aspect {
        (height * aspect, height)
    } else {
        (width, width / aspect)
    };
    Rect::new((width - w) / 2.0, (height - h) / 2.0, w, h)
}

/// How small the page starts its flight home: the scale that fits `video`, the
/// video's place in the page at home, into the window's content of `width` by
/// `height`.
#[must_use]
pub fn flight_scale(width: f64, height: f64, video: Rect) -> f64 {
    if video.width <= 0.0 || video.height <= 0.0 {
        return 1.0;
    }
    (width / video.width).min(height / video.height)
}

/// Where the window opens: in the bottom right of `visible`, the screen's area
/// clear of the Dock and menu bar, inset from its edges. Both rectangles use the
/// screen's own coordinates, with the origin at the bottom left.
#[must_use]
pub fn window_frame(visible: Rect, video: VideoSize) -> Rect {
    let aspect = video.aspect();
    let (min_w, min_h) = min_size(video);
    // The long side opens at `WIDTH`, within the screen's width and half its height.
    let (mut width, mut height) = if aspect >= 1.0 {
        (WIDTH, WIDTH / aspect)
    } else {
        (WIDTH * aspect, WIDTH)
    };
    let room_w = visible.width - 2.0 * SCREEN_INSET;
    let room_h = visible.height / 2.0;
    let shrink = (room_w / width).min(room_h / height).min(1.0);
    width = (width * shrink).max(min_w);
    height = (height * shrink).max(min_h);
    Rect::new(
        visible.x + visible.width - width - SCREEN_INSET,
        visible.y + SCREEN_INSET,
        width,
        height,
    )
}

/// The smallest the window may be, at a video's shape: its long side is
/// `MIN_WIDTH`.
#[must_use]
pub fn min_size(video: VideoSize) -> (f64, f64) {
    let aspect = video.aspect();
    if aspect >= 1.0 {
        (MIN_WIDTH, MIN_WIDTH / aspect)
    } else {
        (MIN_WIDTH * aspect, MIN_WIDTH)
    }
}

/// Where a call's window opens, its bar included, for content of `size`: in the
/// bottom right of `visible`, as [`window_frame`] does. Never under the smallest
/// size, nor over its share of the screen, whatever the page asks for.
#[must_use]
pub fn call_frame(visible: Rect, size: VideoSize) -> Rect {
    let fit = |asked: u32, min: f64, room: f64| f64::from(asked).min(room * CALL_MOST).max(min);
    let width = fit(size.width, CALL_MIN.0, visible.width);
    let height = fit(size.height, CALL_MIN.1, visible.height) + BAR;
    Rect::new(
        visible.x + visible.width - width - SCREEN_INSET,
        visible.y + SCREEN_INSET,
        width,
        height,
    )
}

/// A button over the floating video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// Closes the window and pauses the video. Top left.
    Close,
    /// Shows the video's tab. Top right.
    Back,
    /// Plays or pauses. In the middle.
    Play,
    /// Goes to the song before. Only on the music player.
    Previous,
    /// Goes to the next song. Only on the music player.
    Next,
}

impl Button {
    /// The buttons over a video, in drawing order.
    const VIDEO: [Self; 3] = [Self::Close, Self::Back, Self::Play];
    /// The buttons on the music player, in drawing order.
    const MUSIC: [Self; 5] = [
        Self::Close,
        Self::Previous,
        Self::Play,
        Self::Next,
        Self::Back,
    ];

    /// The buttons over `kind`, in drawing order. A call has nothing to play or
    /// pause.
    #[must_use]
    pub fn over(kind: Kind) -> &'static [Self] {
        match kind {
            Kind::Video => &Self::VIDEO,
            Kind::Call | Kind::Document => &Self::VIDEO[..2],
            Kind::Music => &Self::MUSIC,
        }
    }

    /// Where the button over `kind` sits, top-left origin: in a video's window
    /// or a music player `width` by `height`, or in a call's bar of that size.
    #[must_use]
    pub fn frame(self, kind: Kind, width: f64, height: f64) -> Rect {
        if kind == Kind::Music {
            return music_player::button_frame(self, width, height);
        }
        let pad = if kind.has_bar() {
            (BAR - BUTTON) / 2.0
        } else {
            PAD
        };
        match self {
            Self::Close => Rect::new(pad, pad, BUTTON, BUTTON),
            Self::Back => Rect::new(width - pad - BUTTON, pad, BUTTON, BUTTON),
            Self::Play | Self::Previous | Self::Next => Rect::new(
                (width - BUTTON) / 2.0,
                (height - BUTTON) / 2.0,
                BUTTON,
                BUTTON,
            ),
        }
    }

    /// The side of the button over `kind`.
    #[must_use]
    pub fn size(self, kind: Kind) -> f64 {
        match (kind, self) {
            (Kind::Music, Self::Play) => PLAY,
            (Kind::Music, Self::Close) => MUSIC_CLOSE,
            _ => BUTTON,
        }
    }

    /// The size of its symbol over `kind`.
    #[must_use]
    pub fn symbol_size(self, kind: Kind) -> f64 {
        match (kind, self) {
            (Kind::Music, Self::Close) => MUSIC_CLOSE_SYMBOL,
            (Kind::Music, Self::Play | Self::Previous | Self::Next) => PLAY_SYMBOL,
            _ => SYMBOL,
        }
    }

    /// True when it shows only while the pointer is over the window.
    #[must_use]
    pub fn waits(self, kind: Kind) -> bool {
        match kind {
            Kind::Video => true,
            Kind::Music => matches!(self, Self::Close | Self::Back),
            Kind::Call | Kind::Document => false,
        }
    }

    /// The button over `kind` under a point, top-left origin. `None` drags the
    /// window.
    #[must_use]
    pub fn at(kind: Kind, width: f64, height: f64, x: f64, y: f64) -> Option<Self> {
        Self::over(kind).iter().copied().find(|b| {
            let r = b.frame(kind, width, height);
            x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height
        })
    }

    /// The SF Symbol it shows. The play button shows what it will do.
    #[must_use]
    pub fn symbol(self, playing: bool) -> &'static str {
        match (self, playing) {
            (Self::Close, _) => "xmark",
            (Self::Back, _) => "arrow.up.backward.and.arrow.down.forward",
            (Self::Play, true) => "pause.fill",
            (Self::Play, false) => "play.fill",
            (Self::Previous, _) => "backward.fill",
            (Self::Next, _) => "forward.fill",
        }
    }

    /// Its tooltip and accessibility label.
    #[must_use]
    pub fn label(self, playing: bool) -> &'static str {
        match (self, playing) {
            (Self::Close, _) => CLOSE_LABEL,
            (Self::Back, _) => BACK_LABEL,
            (Self::Play, true) => "Pause",
            (Self::Play, false) => "Play",
            (Self::Previous, _) => "Previous",
            (Self::Next, _) => "Next",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_video_fits_its_page_centered() {
        let r = video_in(1200.0, 900.0, HD);
        assert_eq!((r.x, r.width), (0.0, 1200.0));
        assert!((r.height - 675.0).abs() < 1e-9);
        assert!((r.y - 112.5).abs() < 1e-9);
        let tall = video_in(1000.0, 400.0, HD);
        assert!((tall.width - 400.0 * 16.0 / 9.0).abs() < 1e-9);
        assert_eq!(tall.height, 400.0);
    }

    #[test]
    fn the_flight_starts_at_the_windows_size() {
        let home = video_in(1200.0, 900.0, HD);
        let s = flight_scale(400.0, 225.0, home);
        assert!((s - 1.0 / 3.0).abs() < 1e-9);
        assert_eq!(
            flight_scale(400.0, 225.0, Rect::new(0.0, 0.0, 0.0, 0.0)),
            1.0
        );
    }

    #[test]
    fn coming_back_to_a_tab_on_screen_flies_home() {
        assert_eq!(End::Returned.exit(true, false), Exit::Fly);
    }

    #[test]
    fn reduce_motion_or_no_home_fades() {
        assert_eq!(End::Returned.exit(true, true), Exit::Fade);
        assert_eq!(End::Returned.exit(false, false), Exit::Fade);
        assert_eq!(End::Closed.exit(true, false), Exit::Fade);
    }

    #[test]
    fn page_or_tab_endings_cut() {
        for end in [End::PageLeft, End::TabGone, End::Replaced] {
            assert_eq!(end.exit(true, false), Exit::Cut);
        }
    }

    const HD: VideoSize = VideoSize {
        width: 1920,
        height: 1080,
    };

    fn on_screen() -> TabState {
        TabState {
            shown: true,
            ..TabState::default()
        }
    }

    #[test]
    fn the_tab_on_screen_may_ask() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        assert_eq!(
            pip.request(tab, HD, on_screen()),
            Answer::Show { replaces: None }
        );
        let f = pip.floating().unwrap_or_else(|| unreachable!());
        assert_eq!((f.tab, f.origin, f.playing), (tab, Origin::Asked, true));
    }

    #[test]
    fn hidden_agent_split_and_fullscreen_tabs_are_refused() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        for state in [
            TabState::default(),
            TabState {
                agent: true,
                ..on_screen()
            },
            TabState {
                split: true,
                ..on_screen()
            },
            TabState {
                fullscreen: true,
                ..on_screen()
            },
        ] {
            assert_eq!(pip.request(tab, HD, state), Answer::Refuse);
        }
        assert!(pip.floating().is_none());
    }

    #[test]
    fn a_new_request_replaces_the_old_video() {
        let mut pip = PictureInPicture::default();
        let (a, b) = (TabId::new(), TabId::new());
        pip.request(a, HD, on_screen());
        let Answer::Show { replaces } = pip.request(b, HD, on_screen()) else {
            unreachable!()
        };
        assert_eq!(replaces.map(|f| f.tab), Some(a));
        assert_eq!(pip.tab(), Some(b));
        assert!(End::Replaced.pauses() && End::Replaced.tells_page());
    }

    #[test]
    fn leaving_a_tab_with_a_video_floats_it() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        assert_eq!(pip.left(tab, TabState::default()), None);
        pip.report(tab, PipEvent::Video(Some(HD)));
        assert_eq!(pip.left(tab, TabState::default()), Some(None));
        assert_eq!(pip.floating().map(|f| f.origin), Some(Origin::Auto));
        // Leaving it again while it floats changes nothing.
        assert_eq!(pip.left(tab, TabState::default()), None);
    }

    #[test]
    fn a_video_that_stopped_does_not_float() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        pip.report(tab, PipEvent::Video(Some(HD)));
        pip.report(tab, PipEvent::Video(None));
        assert_eq!(pip.left(tab, TabState::default()), None);
    }

    #[test]
    fn the_setting_turns_auto_off() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        pip.report(tab, PipEvent::Video(Some(HD)));
        pip.set_auto(false);
        assert!(!pip.auto());
        assert_eq!(pip.left(tab, TabState::default()), None);
        pip.set_auto(true);
        assert_eq!(pip.left(tab, TabState::default()), Some(None));
    }

    #[test]
    fn agent_split_and_fullscreen_tabs_never_float_by_themselves() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        pip.report(tab, PipEvent::Video(Some(HD)));
        for state in [
            TabState {
                agent: true,
                ..TabState::default()
            },
            TabState {
                split: true,
                ..TabState::default()
            },
            TabState {
                fullscreen: true,
                ..TabState::default()
            },
        ] {
            assert_eq!(pip.left(tab, state), None);
        }
    }

    #[test]
    fn leaving_another_video_tab_replaces_the_floating_one() {
        let mut pip = PictureInPicture::default();
        let (a, b) = (TabId::new(), TabId::new());
        pip.report(a, PipEvent::Video(Some(HD)));
        pip.report(b, PipEvent::Video(Some(HD)));
        pip.left(a, TabState::default());
        let replaced = pip.left(b, TabState::default());
        assert_eq!(replaced.flatten().map(|f| f.tab), Some(a));
        assert_eq!(pip.tab(), Some(b));
    }

    #[test]
    fn returning_to_the_tab_brings_the_video_back() {
        let mut pip = PictureInPicture::default();
        let (tab, other) = (TabId::new(), TabId::new());
        pip.report(tab, PipEvent::Video(Some(HD)));
        pip.left(tab, TabState::default());
        assert_eq!(pip.shown(other), None);
        assert_eq!(pip.shown(tab), Some(End::Returned));
        assert!(pip.floating().is_none());
        assert!(End::Returned.tells_page() && !End::Returned.pauses());
    }

    #[test]
    fn leaving_the_app_floats_the_tab_on_screen_until_you_return() {
        let mut pip = PictureInPicture::default();
        let (tab, other) = (TabId::new(), TabId::new());
        assert!(!pip.left_app(tab, on_screen()));
        pip.report(tab, PipEvent::Video(Some(HD)));
        assert!(pip.left_app(tab, on_screen()));
        assert_eq!(pip.floating().map(|f| f.origin), Some(Origin::Away));
        // Another tab came on screen meanwhile. It returns with its own.
        assert_eq!(pip.back_in_app(other), None);
        assert_eq!(pip.back_in_app(tab), Some(End::Returned));
        assert_eq!(pip.back_in_app(tab), None);
    }

    #[test]
    fn leaving_the_app_follows_the_rules_of_leaving_a_tab() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        pip.report(tab, PipEvent::Video(Some(HD)));
        let agent = TabState {
            agent: true,
            ..on_screen()
        };
        assert!(!pip.left_app(tab, agent));
        pip.set_auto(false);
        assert!(!pip.left_app(tab, on_screen()));
    }

    #[test]
    fn changing_apps_leaves_what_floats_alone() {
        let mut pip = PictureInPicture::default();
        let (tab, other) = (TabId::new(), TabId::new());
        pip.report(other, PipEvent::Video(Some(HD)));
        pip.request(tab, HD, on_screen());
        assert!(!pip.left_app(other, on_screen()));
        assert_eq!(pip.tab(), Some(tab));
        // The page asked for it, so it stays as you come back.
        assert_eq!(pip.back_in_app(tab), None);
    }

    #[test]
    fn leaving_the_app_in_a_call_asks_the_page_for_its_window() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        pip.report(tab, PipEvent::Call(true));
        pip.report(tab, PipEvent::Enters(true));
        assert!(pip.left_app(tab, on_screen()));
        let answer = pip.document(tab, ASKED, on_screen());
        assert_eq!(answer, DocumentAnswer::Fill);
        assert_eq!(pip.back_in_app(tab), Some(End::Returned));
    }

    #[test]
    fn the_page_leaving_or_the_tab_closing_ends_it() {
        let mut pip = PictureInPicture::default();
        let (tab, other) = (TabId::new(), TabId::new());
        pip.request(tab, HD, on_screen());
        assert_eq!(pip.report(other, PipEvent::Exit), None);
        assert_eq!(pip.report(tab, PipEvent::Exit), Some(End::PageLeft));
        pip.request(tab, HD, on_screen());
        assert_eq!(pip.forget(other), None);
        assert_eq!(pip.forget(tab), Some(End::TabGone));
        assert!(!End::PageLeft.tells_page() && !End::TabGone.tells_page());
    }

    #[test]
    fn closing_pauses() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        pip.request(tab, HD, on_screen());
        let (f, why) = pip.end(End::Closed).unwrap_or_else(|| unreachable!());
        assert_eq!(f.tab, tab);
        assert!(why.pauses() && why.tells_page());
        assert!(pip.end(End::Closed).is_none());
    }

    #[test]
    fn playing_follows_the_floating_tab_only() {
        let mut pip = PictureInPicture::default();
        let (tab, other) = (TabId::new(), TabId::new());
        pip.request(tab, HD, on_screen());
        pip.report(other, PipEvent::Playing(false));
        assert_eq!(pip.floating().map(|f| f.playing), Some(true));
        pip.report(tab, PipEvent::Playing(false));
        assert_eq!(pip.floating().map(|f| f.playing), Some(false));
    }

    #[test]
    fn the_window_sits_in_the_bottom_right_at_the_video_shape() {
        let visible = Rect::new(0.0, 80.0, 1512.0, 900.0);
        let r = window_frame(visible, HD);
        assert!((r.width - WIDTH).abs() < 1e-9);
        assert!((r.height - WIDTH * 9.0 / 16.0).abs() < 1e-9);
        assert!((r.x + r.width - (1512.0 - SCREEN_INSET)).abs() < 1e-9);
        assert!((r.y - (80.0 + SCREEN_INSET)).abs() < 1e-9);
    }

    #[test]
    fn a_tall_video_fits_half_the_screen() {
        let visible = Rect::new(0.0, 0.0, 1280.0, 600.0);
        let tall = VideoSize {
            width: 1080,
            height: 1920,
        };
        let r = window_frame(visible, tall);
        assert!(r.height <= 300.0 + 1e-9);
        assert!((r.width / r.height - 9.0 / 16.0).abs() < 1e-9);
    }

    #[test]
    fn odd_shapes_are_kept_in_bounds() {
        let strip = VideoSize {
            width: 4000,
            height: 10,
        };
        assert!((strip.aspect() - MAX_ASPECT).abs() < 1e-9);
        let (w, h) = min_size(HD);
        assert!((w - MIN_WIDTH).abs() < 1e-9 && (w / h - 16.0 / 9.0).abs() < 1e-9);
    }

    #[test]
    fn buttons_sit_in_the_corners_and_middle() {
        let (w, h) = (400.0, 225.0);
        let at = |x, y| Button::at(Kind::Video, w, h, x, y);
        assert_eq!(at(PAD + 1.0, PAD + 1.0), Some(Button::Close));
        assert_eq!(at(w - PAD - 1.0, PAD + 1.0), Some(Button::Back));
        assert_eq!(at(w / 2.0, h / 2.0), Some(Button::Play));
        assert_eq!(at(w / 4.0, h - PAD), None);
    }

    #[test]
    fn a_call_has_no_play_button() {
        for kind in [Kind::Call, Kind::Document] {
            let at = |x| Button::at(kind, 400.0, BAR, x, BAR / 2.0);
            assert_eq!(Button::over(kind), &[Button::Close, Button::Back]);
            assert_eq!(at(BAR / 2.0), Some(Button::Close));
            assert_eq!(at(200.0), None);
            assert_eq!(at(400.0 - BAR / 2.0), Some(Button::Back));
        }
    }

    const ASKED: VideoSize = VideoSize {
        width: 360,
        height: 420,
    };

    /// A tab in a call whose page opens its own window, just left.
    fn left_a_call() -> (PictureInPicture, TabId) {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        pip.report(tab, PipEvent::Call(true));
        pip.report(tab, PipEvent::Enters(true));
        assert_eq!(pip.left(tab, TabState::default()), Some(None));
        (pip, tab)
    }

    #[test]
    fn leaving_a_call_shows_the_window_its_page_opens() {
        let (mut pip, tab) = left_a_call();
        let waiting = |p: &PictureInPicture| p.floating().map(|f| (f.kind, f.waiting));
        assert_eq!(waiting(&pip), Some((Kind::Document, true)));
        let answer = pip.document(tab, ASKED, TabState::default());
        assert_eq!(answer, DocumentAnswer::Fill);
        assert_eq!(waiting(&pip), Some((Kind::Document, false)));
        // Muting both the camera and the microphone does not close it.
        assert_eq!(pip.report(tab, PipEvent::Call(false)), None);
        assert_eq!(pip.shown(tab), Some(End::Returned));
    }

    fn midas() -> Track {
        Track {
            title: "Midas".into(),
            artist: "Wunderhorse".into(),
            playing: true,
            previous: true,
            next: true,
            cover: "https://i.example/midas".into(),
            position: None,
        }
    }

    #[test]
    fn leaving_a_song_shows_the_music_player() {
        let heard = TabState {
            sound: true,
            ..TabState::default()
        };
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        assert_eq!(pip.left(tab, heard), None, "sound with no song");
        pip.set_track(tab, Some(midas()));
        assert_eq!(pip.left(tab, TabState::default()), None, "silent");
        assert_eq!(pip.left(tab, heard), Some(None));
        assert_eq!(pip.floating().map(|f| f.kind), Some(Kind::Music));
        assert_eq!(pip.set_track(tab, Some(midas())), None, "the next song");
        assert_eq!(pip.report(tab, PipEvent::Exit), None);
        assert_eq!(pip.shown(tab), Some(End::Returned));

        assert!(pip.left_app(tab, heard));
        assert_eq!(pip.back_in_app(tab), Some(End::Returned));
        pip.left(tab, heard);
        assert_eq!(pip.set_track(tab, None), Some(End::PageLeft));

        pip.set_track(tab, Some(midas()));
        pip.report(tab, PipEvent::Video(Some(HD)));
        pip.left(tab, heard);
        assert_eq!(pip.floating().map(|f| f.kind), Some(Kind::Video));
    }

    #[test]
    fn a_cover_shows_for_its_own_song_until_the_next_one_comes() {
        let tab = TabId::new();
        let mut pip = PictureInPicture::default();
        pip.set_track(tab, Some(midas()));
        assert!(!pip.set_cover(tab, "https://i.example/old", Some(vec![1])));
        assert_eq!(pip.cover(tab), None);
        assert!(pip.set_cover(tab, &midas().cover, Some(vec![2])));
        let mut next = midas();
        next.cover = "https://i.example/next".into();
        pip.set_track(tab, Some(next.clone()));
        assert_eq!(pip.cover(tab), Some(&[2][..]), "no blink");
        assert!(pip.set_cover(tab, &next.cover, None));
        assert_eq!(pip.cover(tab), None, "it could not be had");
        pip.set_cover(tab, &next.cover, Some(vec![3]));
        next.cover = String::new();
        pip.set_track(tab, Some(next));
        assert_eq!(pip.cover(tab), None, "a song with none");
    }

    #[test]
    fn the_music_players_buttons_sit_apart_in_a_row() {
        let (width, height) = crate::tokens::pip::MUSIC;
        let row = [Button::Previous, Button::Play, Button::Next]
            .map(|b| b.frame(Kind::Music, width, height));
        assert!(row.windows(2).all(|p| p[0].x + p[0].width < p[1].x));
        let play = Button::Play.frame(Kind::Music, width, height);
        let hit = Button::at(Kind::Music, width, height, play.x + 1.0, play.y + 1.0);
        assert_eq!(hit, Some(Button::Play));
    }

    #[test]
    fn a_handler_alone_is_not_a_call() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        pip.report(tab, PipEvent::Enters(true));
        assert_eq!(pip.left(tab, TabState::default()), None);
    }

    #[test]
    fn a_call_that_opens_no_window_floats_whole() {
        let (mut pip, tab) = left_a_call();
        assert!(pip.no_document(tab));
        assert_eq!(pip.floating().map(|f| f.kind), Some(Kind::Call));
        assert!(!pip.no_document(tab));
    }

    #[test]
    fn a_window_that_comes_after_you_returned_is_closed() {
        let (mut pip, tab) = left_a_call();
        assert_eq!(pip.shown(tab), Some(End::Returned));
        let late = pip.document(tab, ASKED, on_screen());
        assert_eq!(late, DocumentAnswer::Refuse);
        // One you open from the page after that shows.
        let asked = pip.document(tab, ASKED, on_screen());
        assert_eq!(asked, DocumentAnswer::Show { replaces: None });
    }

    #[test]
    fn a_window_you_opened_stays_when_you_return() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        pip.document(tab, ASKED, on_screen());
        assert_eq!(pip.left(tab, TabState::default()), None);
        assert_eq!(pip.shown(tab), None);
        assert_eq!(
            pip.report(tab, PipEvent::DocumentClosed),
            Some(End::PageLeft)
        );
    }

    #[test]
    fn a_window_from_an_agents_or_hidden_tab_is_closed() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        let agent = TabState {
            agent: true,
            ..on_screen()
        };
        for state in [agent, TabState::default()] {
            assert_eq!(pip.document(tab, ASKED, state), DocumentAnswer::Refuse);
        }
        assert!(pip.floating().is_none());
    }

    #[test]
    fn a_video_takes_the_place_of_its_pages_window() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        pip.document(tab, ASKED, on_screen());
        let Answer::Show { replaces } = pip.request(tab, HD, on_screen()) else {
            unreachable!()
        };
        assert_eq!(replaces.map(|f| f.kind), Some(Kind::Document));
        // The old window closing late does not end the video.
        assert_eq!(pip.report(tab, PipEvent::DocumentClosed), None);
    }

    #[test]
    fn a_calls_window_keeps_to_the_screen() {
        let screen = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let size = |width, height| {
            let r = call_frame(screen, VideoSize { width, height });
            (r.width, r.height - BAR)
        };
        assert_eq!(size(360, 420), (360.0, 420.0));
        assert_eq!(size(9000, 9000), (800.0, 640.0));
        assert_eq!(size(1, 1), CALL_MIN);
        let r = call_frame(screen, ASKED);
        assert_eq!((r.x + r.width, r.y), (1000.0 - SCREEN_INSET, SCREEN_INSET));
    }

    #[test]
    fn leaving_a_tab_in_a_call_floats_the_whole_page() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        pip.report(tab, PipEvent::Call(true));
        assert_eq!(pip.left(tab, TabState::default()), Some(None));
        let f = pip.floating().unwrap_or_else(|| unreachable!());
        assert_eq!(
            (f.kind, f.origin, f.video),
            (Kind::Call, Origin::Auto, CALL_SIZE)
        );
    }

    #[test]
    fn a_call_floats_ahead_of_a_video() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        pip.report(tab, PipEvent::Video(Some(HD)));
        pip.report(tab, PipEvent::Call(true));
        pip.left(tab, TabState::default());
        assert_eq!(pip.floating().map(|f| f.kind), Some(Kind::Call));
    }

    #[test]
    fn leaving_a_video_never_replaces_a_floating_call() {
        let (mut pip, call) = left_a_call();
        let video = TabId::new();
        pip.report(video, PipEvent::Video(Some(HD)));
        assert_eq!(pip.left(video, TabState::default()), None);
        // Muted, it is still the call.
        pip.document(call, ASKED, TabState::default());
        pip.report(call, PipEvent::Call(false));
        assert_eq!(pip.left(video, TabState::default()), None);
        assert_eq!(pip.tab(), Some(call));
        // Asking for it yourself does replace it.
        let Answer::Show { replaces } = pip.request(video, HD, on_screen()) else {
            unreachable!()
        };
        assert_eq!(replaces.map(|f| f.tab), Some(call));
    }

    #[test]
    fn a_video_whose_call_ended_can_be_replaced() {
        let mut pip = PictureInPicture::default();
        let (call, video) = (TabId::new(), TabId::new());
        pip.report(video, PipEvent::Video(Some(HD)));
        pip.request(call, HD, on_screen());
        pip.report(call, PipEvent::Call(true));
        assert_eq!(pip.left(video, TabState::default()), None);
        pip.report(call, PipEvent::Call(false));
        let replaced = pip.left(video, TabState::default());
        assert_eq!(replaced.flatten().map(|f| f.tab), Some(call));
    }

    #[test]
    fn a_call_in_another_window_stops_only_automatic_floating() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        pip.report(tab, PipEvent::Video(Some(HD)));
        pip.set_call_elsewhere(true);
        assert_eq!(pip.left(tab, TabState::default()), None);
        assert!(!pip.left_app(tab, on_screen()));
        let asked = pip.request(tab, HD, on_screen());
        assert_eq!(asked, Answer::Show { replaces: None });
        pip.end(End::Closed);
        pip.set_call_elsewhere(false);
        assert_eq!(pip.left(tab, TabState::default()), Some(None));
    }

    #[test]
    fn hanging_up_ends_a_floating_call() {
        let mut pip = PictureInPicture::default();
        let (tab, other) = (TabId::new(), TabId::new());
        pip.report(tab, PipEvent::Call(true));
        pip.left(tab, TabState::default());
        // The page's own video leaving is not the call ending.
        assert_eq!(pip.report(tab, PipEvent::Exit), None);
        assert_eq!(pip.report(other, PipEvent::Call(false)), None);
        assert_eq!(pip.report(tab, PipEvent::Call(false)), Some(End::PageLeft));
        assert_eq!(pip.left(tab, TabState::default()), None);
    }

    #[test]
    fn a_call_follows_the_same_rules_as_a_video() {
        let mut pip = PictureInPicture::default();
        let tab = TabId::new();
        pip.report(tab, PipEvent::Call(true));
        pip.set_auto(false);
        assert_eq!(pip.left(tab, TabState::default()), None);
        pip.set_auto(true);
        let agent = TabState {
            agent: true,
            ..TabState::default()
        };
        assert_eq!(pip.left(tab, agent), None);
        pip.forget(tab);
        assert_eq!(pip.left(tab, TabState::default()), None);
    }

    #[test]
    fn the_play_button_shows_what_it_will_do() {
        assert_eq!(Button::Play.symbol(true), "pause.fill");
        assert_eq!(Button::Play.symbol(false), "play.fill");
        assert_eq!(Button::Play.label(false), "Play");
        assert_eq!(Button::Back.label(true), BACK_LABEL);
    }
}
