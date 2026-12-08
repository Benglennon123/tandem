//! Picture in picture: a tab's video in a small floating window.
//!
//! A page asks for it with `requestPictureInPicture()`, or it starts by itself when
//! you leave a tab whose video plays with sound, unless that is turned off in
//! settings. Leaving a tab in a call, one using the camera, microphone or screen,
//! floats its whole page instead, so you still see the call. One tab floats at a
//! time. The window closes, and the video goes
//! back to its page, when you return to its tab, press its back button, close it,
//! or the page leaves picture in picture. Closing it pauses the video.
//!
//! The window floats in the bottom right corner of the screen, at the video's
//! shape. Its buttons show while the pointer is over it. The AppKit side is
//! `mac::controller::pip`.

use std::collections::{HashMap, HashSet};

use tandem_core::TabId;

use super::layout::Rect;
use crate::tokens::pip::{BUTTON, MIN_WIDTH, PAD, SCREEN_INSET, WIDTH};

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
}

/// What floats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One video, lifted over the page.
    Video,
    /// A call: the whole page, as it lays out at the window's size.
    Call,
}

/// The shape a call's window opens at.
pub const CALL_SHAPE: VideoSize = VideoSize {
    width: 16,
    height: 10,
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

/// Every tab's video, and the one floating.
#[derive(Debug, Clone, Default)]
pub struct PictureInPicture {
    /// The video each tab would float if you left it.
    videos: HashMap<TabId, VideoSize>,
    /// The tabs in a call. Each floats its whole page if you leave it.
    calls: HashSet<TabId>,
    floating: Option<Floating>,
    /// Automatic picture in picture is off.
    auto_off: bool,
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

    /// True while the tab's page uses the camera, microphone or screen: a call.
    #[must_use]
    pub fn in_call(&self, tab: TabId) -> bool {
        self.calls.contains(&tab)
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
                None
            }
            PipEvent::Call(false) => {
                self.calls.remove(&tab);
                let call = self.floating.is_some_and(|f| f.kind == Kind::Call);
                if call {
                    self.end_if(tab, End::PageLeft)
                } else {
                    None
                }
            }
            PipEvent::Exit if self.floating.is_some_and(|f| f.kind == Kind::Call) => None,
            PipEvent::Exit => self.end_if(tab, End::PageLeft),
            // Answered with `request`.
            PipEvent::Request(_) => None,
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

    /// You left `tab` for another. Returns the floating video it replaces, as
    /// `Some(old)`, when the tab starts floating, and `None` when it does not.
    /// `Some(None)` means it floats and nothing was floating before. A call
    /// floats its whole page, ahead of any video.
    pub fn left(&mut self, tab: TabId, state: TabState) -> Option<Option<Floating>> {
        if self.auto_off || state.agent || state.split || state.fullscreen {
            return None;
        }
        if self.tab() == Some(tab) {
            return None;
        }
        if self.calls.contains(&tab) {
            return Some(self.start(tab, Kind::Call, Origin::Auto, CALL_SHAPE));
        }
        let video = *self.videos.get(&tab)?;
        Some(self.start(tab, Kind::Video, Origin::Auto, video))
    }

    /// `tab` came on screen. Its floating video comes back to it.
    pub fn shown(&mut self, tab: TabId) -> Option<End> {
        self.end_if(tab, End::Returned)
    }

    /// Ends the floating video for `why`, whatever its tab.
    pub fn end(&mut self, why: End) -> Option<(Floating, End)> {
        self.floating.take().map(|f| (f, why))
    }

    /// The tab closed, unloaded or moved away. Forgets its video.
    pub fn forget(&mut self, tab: TabId) -> Option<End> {
        self.videos.remove(&tab);
        self.calls.remove(&tab);
        self.end_if(tab, End::TabGone)
    }

    fn start(
        &mut self,
        tab: TabId,
        kind: Kind,
        origin: Origin,
        video: VideoSize,
    ) -> Option<Floating> {
        let before = self.floating.take().filter(|f| f.tab != tab);
        self.floating = Some(Floating {
            tab,
            kind,
            origin,
            video,
            playing: true,
        });
        before
    }

    fn end_if(&mut self, tab: TabId, why: End) -> Option<End> {
        if self.tab() != Some(tab) {
            return None;
        }
        self.floating = None;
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

/// A button over the floating video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// Closes the window and pauses the video. Top left.
    Close,
    /// Shows the video's tab. Top right.
    Back,
    /// Plays or pauses. In the middle.
    Play,
}

impl Button {
    /// Every button, in drawing order.
    pub const ALL: [Self; 3] = [Self::Close, Self::Back, Self::Play];

    /// The buttons over `kind`, in drawing order. A call has nothing to play or
    /// pause.
    #[must_use]
    pub fn over(kind: Kind) -> &'static [Self] {
        match kind {
            Kind::Video => &Self::ALL,
            Kind::Call => &Self::ALL[..2],
        }
    }

    /// Where the button sits in a window `width` by `height`, top-left origin.
    #[must_use]
    pub fn frame(self, width: f64, height: f64) -> Rect {
        match self {
            Self::Close => Rect::new(PAD, PAD, BUTTON, BUTTON),
            Self::Back => Rect::new(width - PAD - BUTTON, PAD, BUTTON, BUTTON),
            Self::Play => Rect::new(
                (width - BUTTON) / 2.0,
                (height - BUTTON) / 2.0,
                BUTTON,
                BUTTON,
            ),
        }
    }

    /// The button over `kind` under a point, top-left origin. `None` drags the
    /// window.
    #[must_use]
    pub fn at(kind: Kind, width: f64, height: f64, x: f64, y: f64) -> Option<Self> {
        Self::over(kind).iter().copied().find(|b| {
            let r = b.frame(width, height);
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
        let (w, h) = (400.0, 250.0);
        assert_eq!(Button::over(Kind::Call), &[Button::Close, Button::Back]);
        assert_eq!(Button::at(Kind::Call, w, h, w / 2.0, h / 2.0), None);
        assert_eq!(
            Button::at(Kind::Call, w, h, PAD + 1.0, PAD + 1.0),
            Some(Button::Close)
        );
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
            (Kind::Call, Origin::Auto, CALL_SHAPE)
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
