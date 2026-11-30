//! The replay card: a short video of what an agent did in its tab, over the page.
//!
//! "Replay" on the pill opens it. A `sheet` card with the one shadow, headed
//! "Replay" with "Close" at its right, shows the newest picture at once, then plays
//! the video when it is made. Pressing the video plays it again. The frames are on
//! the agent tab, see [`crate::model::replay`]. Making and playing the video, and
//! its files, are in `video`. See ADR 0034.

mod video;

use std::cell::{Cell, RefCell};

use objc2_av_foundation::{AVPlayer, AVPlayerLayer};
use tandem_core::trail::Frame;

use super::*;
use crate::model::replay::{VideoLayout, Videos, card_rect};
use crate::tokens::replay as tokens;

/// The replay card's views, the video playing, and the videos made so far.
pub(super) struct ReplayViews {
    pub(super) host: Retained<EventView>,
    body: Retained<Surface>,
    header: Retained<NSTextField>,
    close: Retained<NSTextField>,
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
    /// Where "Close" sits across the card.
    close_span: Cell<(f64, f64)>,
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

    /// A press on the card at `x`, `y`: "Close" closes it, the video plays again.
    pub(super) fn replay_press(&mut self, x: f64, y: f64) {
        let (from, to) = self.ui.replay.close_span.get();
        if y < tokens::HEADER {
            if (from..to).contains(&x) {
                self.close_replay();
            }
            return;
        }
        video::restart(&self.ui.replay);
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
        let card = card_rect(chrome.content, (layout.width, layout.height));
        replay.host.setFrame(ns_rect(card));
        replay
            .body
            .setFrame(ns_rect(Rect::new(0.0, 0.0, card.width, card.height)));
        let pad = space::S16;
        let close_w = text_width(&replay.close);
        place_label(&replay.header, pad, card.width / 2.0, tokens::HEADER);
        let close_x = card.width - pad - close_w;
        place_label(&replay.close, close_x, close_w, tokens::HEADER);
        replay
            .close_span
            .set((close_x - space::S8, close_x + close_w + space::S8));
        let screen = Rect::new(
            0.0,
            tokens::HEADER,
            card.width,
            card.height - tokens::HEADER,
        );
        replay.screen.setFrame(ns_rect(screen));
        replay.poster.setFrame(ns_rect(screen));
        video::fit(replay);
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
    host.setHidden(true);
    let body = Surface::new(mtm, Fill::Sheet, radius::SHEET);
    body.set_shadow(true);
    host.addSubview(&body);
    let header = label(mtm, "Replay", text::CAPTION, Face::Ui, Color::Ink3);
    body.addSubview(&header);
    let close = label(mtm, "Close", text::CAPTION, Face::Ui, Color::Ink2);
    body.addSubview(&close);
    let poster = NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO);
    poster.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    body.addSubview(&poster);
    let screen = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
    screen.setWantsLayer(true);
    body.addSubview(&screen);
    root.addSubview(&host);
    ReplayViews {
        host,
        body,
        header,
        close,
        poster,
        screen,
        player: RefCell::new(None),
        open: Cell::new(None),
        making: Cell::new(None),
        videos: RefCell::new(Videos::new(tandem_core::paths::replay_dir(
            &tandem_core::paths::default_profile_dir(),
        ))),
        close_span: Cell::new((0.0, 0.0)),
        on: Cell::new(true),
        controller: Weak::from(controller),
    }
}
