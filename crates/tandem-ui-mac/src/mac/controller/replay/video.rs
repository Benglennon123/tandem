//! Making the replay's video, playing it, and deleting its files.
//!
//! The pictures' captions are drawn here, on the main thread. The rest of the video
//! is written on a thread of its own, and the result comes back through a
//! [`crate::mac::main_queue`] ticket. A video made of frames that are stale by
//! then, or of a tab that is gone, is deleted at once. See ADR 0034.

use std::path::PathBuf;

use objc2_app_kit::NSAppearanceCustomization;
use objc2_av_foundation::{AVLayerVideoGravityResizeAspect, AVPlayer, AVPlayerLayer};
use objc2_core_graphics::CGColorSpace;
use objc2_core_media::CMTime;
use objc2_foundation::NSURL;

use super::*;
use crate::mac::main_queue::ticket;
use crate::mac::replay::{Job, Palette, Still, caption, picture, write};
use crate::mac::style::{is_dark, reduce_motion};
use crate::model::replay::Shot;

/// Deletes video files. A file already gone is fine.
pub(super) fn remove(paths: Vec<PathBuf>) {
    for path in paths {
        match std::fs::remove_file(&path) {
            Ok(()) => tracing::debug!("replay video deleted"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => tracing::warn!(%error, "could not delete a replay video"),
        }
    }
}

/// Pauses the video and takes its layer away. The poster stays.
pub(super) fn stop(replay: &ReplayViews) {
    if let Some((player, layer)) = replay.player.borrow_mut().take() {
        // SAFETY: plain AVFoundation calls on the main thread.
        unsafe { player.pause() };
        layer.removeFromSuperlayer();
    }
}

/// Plays the video again from its start.
pub(super) fn restart(replay: &ReplayViews) {
    if let Some((player, _)) = replay.player.borrow().as_ref() {
        // SAFETY: plain AVFoundation calls on the main thread.
        unsafe {
            player.seekToTime(CMTime::new(0, 600));
            player.play();
        }
    }
}

/// Pauses a playing video, or plays a paused one.
pub(super) fn toggle(replay: &ReplayViews) {
    if let Some((player, _)) = replay.player.borrow().as_ref() {
        // SAFETY: plain AVFoundation calls on the main thread.
        unsafe {
            if player.rate() > 0.0 {
                player.pause();
            } else {
                player.play();
            }
        }
    }
}

/// Sizes the player's layer to the screen.
pub(super) fn fit(replay: &ReplayViews) {
    if let Some((_, layer)) = replay.player.borrow().as_ref() {
        layer.setFrame(replay.screen.bounds());
    }
}

impl State {
    /// The colors a video is drawn in now.
    fn palette(&self) -> Palette {
        let dark = is_dark(&self.ui.window.effectiveAppearance());
        Palette {
            sheet: Color::Sheet.pair().pick(dark),
            accent: self.appearance.accent().pair().pick(dark),
            ink: Color::Ink.pair().pick(dark),
        }
    }

    /// The pictures of `shots`, ready for the encoder. Draws their captions.
    fn stills(&self, shots: &[Shot], layout: &VideoLayout) -> Vec<Still> {
        let palette = self.palette();
        shots
            .iter()
            .map(|s| Still {
                jpeg: s.frame.jpeg.clone(),
                placed: layout.place(&s.frame),
                caption: caption(self.mtm, &s.caption, layout.band, palette),
            })
            .collect()
    }

    /// Shows `tab`'s newest picture, as the video draws it, until the video plays.
    pub(super) fn show_poster(&self, tab: TabId) {
        let Some(agent) = self.browser.tab(tab).and_then(|t| t.agent.as_ref()) else {
            return;
        };
        let (Some(latest), Some(layout)) = (agent.replay.latest(), self.video_layout(tab)) else {
            return;
        };
        let Some(space) = CGColorSpace::new_device_rgb() else {
            return;
        };
        let still = &self.stills(std::slice::from_ref(latest), &layout)[0];
        let drawn = picture(
            &still.jpeg,
            still.placed,
            still.caption.as_deref(),
            &layout,
            self.palette(),
            &space,
        );
        let image = drawn.map(|cg| {
            let size = NSSize::new(f64::from(layout.width), f64::from(layout.height));
            NSImage::initWithCGImage_size(NSImage::alloc(), &cg, size)
        });
        self.ui.replay.poster.setImage(image.as_deref());
    }

    /// Plays `tab`'s video if one shows its frames now, or starts making it.
    pub(super) fn play_or_make(&mut self, tab: TabId) {
        let replay = &self.ui.replay;
        let Some(version) = self
            .browser
            .tab(tab)
            .and_then(|t| t.agent.as_ref())
            .map(|a| a.replay.version())
        else {
            return;
        };
        let fresh = replay
            .videos
            .borrow()
            .fresh(tab, version)
            .map(std::path::Path::to_path_buf);
        if let Some(path) = fresh {
            self.play(&path);
            return;
        }
        if replay.making.get() == Some((tab, version)) {
            return;
        }
        let Some(layout) = self.video_layout(tab) else {
            return;
        };
        let Some(agent) = self.browser.tab(tab).and_then(|t| t.agent.as_ref()) else {
            return;
        };
        let shots = agent.replay.shots();
        let path = replay.videos.borrow().path_for(tab, version);
        if let Err(error) = std::fs::create_dir_all(replay.videos.borrow().dir()) {
            tracing::warn!(%error, "no folder for replay videos");
            return;
        }
        let job = Job {
            stills: self.stills(&shots, &layout),
            layout,
            fade: !reduce_motion(),
            palette: self.palette(),
            path: path.clone(),
        };
        replay.making.set(Some((tab, version)));
        let weak = replay.controller.clone();
        let done = ticket(move |result: Result<PathBuf, String>| {
            let Some(controller) = weak.load() else {
                // The window closed while the video was made.
                if let Ok(path) = result {
                    remove(vec![path]);
                }
                return;
            };
            controller.with_state(|s| s.video_made(tab, version, result));
        });
        let spawned = std::thread::Builder::new()
            .name("tandem-replay".to_owned())
            .spawn(move || done.complete(write(&job).map(|()| path)));
        if let Err(error) = spawned {
            tracing::warn!(%error, "could not start making the replay");
            replay.making.set(None);
        }
    }

    /// A video of `tab`'s frames at `version` is made, or failed.
    fn video_made(&mut self, tab: TabId, version: u64, result: Result<PathBuf, String>) {
        let replay = &self.ui.replay;
        if replay.making.get() == Some((tab, version)) {
            replay.making.set(None);
        }
        let path = match result {
            Ok(path) => path,
            Err(error) => {
                tracing::warn!(%tab, %error, "no replay video");
                return;
            }
        };
        let now = self
            .browser
            .tab(tab)
            .and_then(|t| t.agent.as_ref())
            .filter(|_| replay.on.get())
            .map(|a| a.replay.version());
        if now.is_none() {
            // The tab closed or went back to the human, or replays were turned off.
            remove(vec![path]);
            return;
        }
        let replaced = replay
            .videos
            .borrow_mut()
            .insert(tab, version, path.clone());
        remove(replaced.into_iter().collect());
        // New steps may have come while it was made. It still plays, and the next
        // "Replay" makes a fresh one.
        if replay.open.get() == Some(tab) {
            self.play(&path);
        }
    }

    /// Plays the video at `path` in the card, from its start.
    fn play(&self, path: &std::path::Path) {
        let replay = &self.ui.replay;
        stop(replay);
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        // SAFETY: plain AVFoundation calls on the main thread, with a file URL.
        let (player, layer) = unsafe {
            let player = AVPlayer::playerWithURL(&url, self.mtm);
            let layer = AVPlayerLayer::playerLayerWithPlayer(Some(&player));
            if let Some(gravity) = AVLayerVideoGravityResizeAspect {
                layer.setVideoGravity(gravity);
            }
            (player, layer)
        };
        if let Some(host) = replay.screen.layer() {
            host.addSublayer(&layer);
        }
        layer.setFrame(replay.screen.bounds());
        // SAFETY: as above.
        unsafe { player.play() };
        *replay.player.borrow_mut() = Some((player, layer));
    }
}
