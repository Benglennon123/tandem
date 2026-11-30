//! The replay card: a short video of what an agent did in its tab, over the page.
//!
//! "Replay" on the pill opens it. A `sheet` card with the one shadow, headed
//! "Replay" with "Close" at its right, shows the newest picture at once, then plays
//! the video when it is made. Pressing the video plays it again. The frames are on
//! the agent tab, see [`crate::model::replay`]. Making and playing the video, and
//! its files, are in `video`. See ADR 0034.

mod transport;
mod video;

use std::cell::{Cell, RefCell};

use objc2_av_foundation::{AVPlayer, AVPlayerLayer};
use tandem_core::trail::Frame;

use self::transport::{FOOT, HEADER, Spots, press_off};
use super::pill::button::{BUTTON, Button, Kind};
use super::*;
use crate::model::pill::{Part, Press};
use crate::model::replay::{VideoLayout, Videos, player};

/// The replay card's views, the video playing, and the videos made so far.
pub(super) struct ReplayViews {
    pub(super) host: Retained<EventView>,
    /// Lays the page back, so the card stands off it whatever the page shows.
    scrim: Retained<Surface>,
    body: Retained<Surface>,
    header: Retained<NSTextField>,
    /// How many steps the video shows.
    count: Retained<NSTextField>,
    close: Button,
    /// Rounds the video's corners.
    frame: Retained<Surface>,
    /// The transport under the video.
    transport: transport::Transport,
    /// The newest picture, shown until the video plays.
    poster: Retained<NSImageView>,
    /// Holds the player's layer.
    screen: Retained<NSView>,
    player: RefCell<Option<(Retained<AVPlayer>, Retained<AVPlayerLayer>)>>,
    /// The tab whose replay the card shows.
    open: Cell<Option<TabId>>,
    /// The tab and frames a video is being made of.
    making: Cell<Option<(TabId, u64)>>,
    videos: RefCell<Videos>,
    /// Where the card and its controls sit, in the host's coordinates.
    spots: RefCell<Spots>,
    press: Cell<Press>,
    /// Frames are kept. The human can turn this off in settings.
    on: Cell<bool>,
    controller: Weak<ChromeController>,
}

impl Drop for ReplayViews {
    fn drop(&mut self) {
        // The window is closing. Its videos go with it.
        video::remove(self.videos.borrow_mut().drain());
    }
}

impl State {
    /// The broker sends a picture of `tab` after a step.
    pub(crate) fn agent_frame(&mut self, tab: TabId, frame: Frame) {
        if !self.ui.replay.on.get() {
            return;
        }
        if let Err(error) = self.browser.push_frame(tab, frame) {
            tracing::debug!(%tab, %error, "frame for a tab that is not an agent's");
            return;
        }
        if self.browser.active_tab().is_some_and(|t| t.id == tab) {
            self.sync_pill(&self.chrome_now());
        }
    }

    /// Turns keeping frames on or off. Off drops every frame and video at once.
    pub(crate) fn set_replay_frames(&mut self, on: bool) {
        self.ui.replay.on.set(on);
        if !on {
            self.browser.clear_frames();
            self.close_replay();
            video::remove(self.ui.replay.videos.borrow_mut().drain());
            self.render(FADE_DURATION);
        }
    }

    /// Sets the folder videos go in. Videos made so far are deleted.
    pub(crate) fn set_replay_dir(&mut self, dir: std::path::PathBuf) {
        let old = std::mem::replace(&mut *self.ui.replay.videos.borrow_mut(), Videos::new(dir));
        let mut old = old;
        video::remove(old.drain());
    }

    /// True while the replay card shows.
    pub(super) fn replay_showing(&self) -> bool {
        self.ui.replay.open.get().is_some()
    }

    /// True when the active tab has frames to replay.
    pub(super) fn can_replay(&self) -> bool {
        self.ui.replay.on.get()
            && self
                .browser
                .active_tab()
                .and_then(|t| t.agent.as_ref())
                .is_some_and(|a| !a.replay.is_empty())
    }

    /// The human pressed "Replay": shows the active tab's replay.
    pub(crate) fn open_replay(&mut self) {
        let Some(tab) = self.browser.active_tab().map(|t| t.id) else {
            return;
        };
        if !self.can_replay() {
            return;
        }
        tracing::debug!(%tab, "replay opened");
        self.ui.replay.open.set(Some(tab));
        self.show_poster(tab);
        let chrome = self.chrome_now();
        self.sync_trail(&chrome);
        self.sync_replay(&chrome);
        self.play_or_make(tab);
    }

    /// Hides the card and stops the video.
    pub(super) fn close_replay(&mut self) {
        let replay = &self.ui.replay;
        replay.open.set(None);
        video::stop(replay);
        fade_out(&replay.host);
        // The trail comes back.
        self.sync_trail(&self.chrome_now());
    }

    /// The pointer did `kind` at `x`, `y` over the replay. "Close" and a press
    /// off the card close it, play pauses or plays, the video plays again.
    pub(super) fn replay_pointer(&mut self, kind: Pointer, x: f64, y: f64) -> bool {
        let replay = &self.ui.replay;
        let spots = replay.spots.borrow().clone();
        let over = spots.part_at(x, y);
        let mut press = replay.press.get();
        let clicked = match kind {
            Pointer::Moved | Pointer::Dragged => {
                press.moved(over);
                None
            }
            Pointer::Exited => {
                press.left();
                None
            }
            Pointer::Down => {
                press.down(over);
                None
            }
            Pointer::Up => press.up(over),
            _ => return true,
        };
        replay.press.set(press);
        replay.close.show(press, Part::Close);
        replay.transport.play.show(press, Part::Play);
        match clicked {
            Some(Part::Close) => self.close_replay(),
            Some(Part::Play) => video::toggle(&self.ui.replay),
            _ if kind == Pointer::Up && press_off(&spots, x, y) => self.close_replay(),
            _ if kind == Pointer::Up && spots.screen.contains(x, y) => {
                video::restart(&self.ui.replay);
            }
            _ => {}
        }
        true
    }

    /// Lays out the card over the active tab's page, or hides it when that tab has
    /// no replay open. Deletes the videos of tabs that are gone.
    pub(super) fn sync_replay(&self, chrome: &ChromeLayout) {
        let replay = &self.ui.replay;
        let gone = replay.videos.borrow_mut().retain(|tab| {
            self.browser
                .tab(tab)
                .and_then(|t| t.agent.as_ref())
                .is_some_and(|a| !a.replay.is_empty())
        });
        video::remove(gone);
        let shown = replay.open.get().filter(|open| {
            self.browser.active_tab().is_some_and(|t| t.id == *open) && self.can_replay()
        });
        let Some(tab) = shown else {
            if replay.open.take().is_some() || !replay.host.isHidden() {
                video::stop(replay);
                fade_out(&replay.host);
            }
            return;
        };
        let Some(layout) = self.video_layout(tab) else {
            return;
        };
        let c = chrome.content;
        let pad = space::S8;
        let p = player(c, c.y, (layout.width, layout.height), HEADER, FOOT, pad);
        replay.host.setFrame(ns_rect(c));
        replay
            .scrim
            .setFrame(ns_rect(Rect::new(0.0, 0.0, c.width, c.height)));
        let card = Rect::new(p.card.x - c.x, p.card.y - c.y, p.card.width, p.card.height);
        replay.body.setFrame(ns_rect(card));
        let steps = self
            .browser
            .tab(tab)
            .and_then(|t| t.agent.as_ref())
            .map_or(0, |a| a.replay.len());
        set_text(&replay.count, &format!("{steps} steps"));
        let edge = ((HEADER - BUTTON) / 2.0).round();
        let lead = space::S16;
        let title_w = text_width(&replay.header);
        place_label(&replay.header, lead, title_w, HEADER);
        place_label(
            &replay.count,
            lead + title_w + space::S8,
            text_width(&replay.count),
            HEADER,
        );
        let close_x = card.width - BUTTON - edge;
        replay.close.place_in(close_x, 0.0, HEADER);
        replay.frame.setFrame(ns_rect(p.screen));
        let inner = Rect::new(0.0, 0.0, p.screen.width, p.screen.height);
        replay.screen.setFrame(ns_rect(inner));
        replay.poster.setFrame(ns_rect(inner));
        video::fit(replay);
        let shots: Vec<crate::model::replay::Shot> = self
            .browser
            .tab(tab)
            .and_then(|t| t.agent.as_ref())
            .map(|a| a.replay.shots())
            .unwrap_or_default();
        let at = |r: Rect| Rect::new(r.x + card.x, r.y + card.y, r.width, r.height);
        let play = self.place_transport(&shots, p.transport);
        *replay.spots.borrow_mut() = Spots {
            card,
            screen: at(p.screen),
            close: Rect::new(card.x + close_x, card.y + edge, BUTTON, BUTTON),
            play: play.map(at),
        };
        fade_in(&replay.host);
    }

    /// The video's size and parts for `tab`'s frames.
    fn video_layout(&self, tab: TabId) -> Option<VideoLayout> {
        let agent = self.browser.tab(tab)?.agent.as_ref()?;
        let shots = agent.replay.shots();
        let frames: Vec<&Frame> = shots.iter().map(|s| &s.frame).collect();
        VideoLayout::for_frames(&frames)
    }
}

/// Fades a hidden card in over `fast`.
fn fade_in(host: &EventView) {
    if host.isHidden() || host.alphaValue() < 1.0 {
        if host.isHidden() {
            host.setAlphaValue(0.0);
            host.setHidden(false);
        }
        animate(FADE_DURATION, || host.setAlphaValue(1.0));
    }
}

/// Fades a shown card out over `fast`, then hides it unless it came back.
fn fade_out(host: &Retained<EventView>) {
    if host.isHidden() {
        return;
    }
    let after = host.clone();
    animate_then(
        FADE_DURATION,
        Ease::In,
        || host.setAlphaValue(0.0),
        move || {
            if after.alphaValue() <= 0.0 {
                after.setHidden(true);
            }
        },
    );
}

/// The replay card, hidden until "Replay" is pressed.
pub(super) fn build_replay(
    mtm: MainThreadMarker,
    controller: &ChromeController,
    root: &NSView,
) -> ReplayViews {
    // Takes clicks and scrolls, so they never reach the page under it.
    let host = EventView::new(mtm, Source::Replay, true, false);
    host.set_handler(handler(controller));
    host.track_pointer();
    host.setHidden(true);
    // Ink, like the agent panel: the page dims, the player stands out of it.
    super::pill::dark(&host);
    let scrim = Surface::new(mtm, Fill::Dim, radius::SHEET);
    scrim.set_passive(true);
    host.addSubview(&scrim);
    let body = Surface::new(mtm, Fill::Paper, radius::SHEET);
    body.set_passive(true);
    body.set_shadow(true);
    host.addSubview(&body);
    let header = label(
        mtm,
        "Replay",
        TypeStyle {
            weight: Weight::Medium,
            ..text::SMALL
        },
        Face::Ui,
        Color::Ink,
    );
    body.addSubview(&header);
    let count = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
    body.addSubview(&count);
    let close = Button::new(mtm, &body, Kind::Icon, Some("xmark"), "Close");
    let frame = Surface::new(mtm, Fill::Clear, radius::ROW);
    frame.set_passive(true);
    frame.set_clips(true);
    body.addSubview(&frame);
    let poster = NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO);
    poster.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    frame.addSubview(&poster);
    let screen = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
    screen.setWantsLayer(true);
    frame.addSubview(&screen);
    let transport = transport::build(mtm, &body);
    root.addSubview(&host);
    ReplayViews {
        host,
        scrim,
        body,
        header,
        count,
        close,
        frame,
        transport,
        poster,
        screen,
        player: RefCell::new(None),
        open: Cell::new(None),
        making: Cell::new(None),
        videos: RefCell::new(Videos::new(tandem_core::paths::replay_dir(
            &tandem_core::paths::default_profile_dir(),
        ))),
        spots: RefCell::new(Spots::default()),
        press: Cell::new(Press::default()),
        on: Cell::new(true),
        controller: Weak::from(controller),
    }
}
