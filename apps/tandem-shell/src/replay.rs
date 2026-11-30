//! Replays of agent tabs: a frame after each step, posted to the chrome, and the
//! temp folder their videos go in, emptied at launch and at quit. See ADR 0034.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};

use tandem_broker::FrameHook;
use tandem_engine_cef::embed::post_to_ui;

/// Whether the broker takes frames. Follows the `replay.frames` setting.
static FRAMES: LazyLock<Arc<AtomicBool>> = LazyLock::new(|| {
    let profile = tandem_core::paths::default_profile_dir();
    let on = tandem_settings::SettingsStore::open(&profile)
        .get()
        .replay
        .frames;
    Arc::new(AtomicBool::new(on))
});

/// The switch the broker reads before each frame.
pub(crate) fn switch() -> Arc<AtomicBool> {
    Arc::clone(&FRAMES)
}

/// Posts each frame to the window that holds its tab. Frames never go anywhere
/// else: not to telemetry, not to disk, not to an agent.
pub(crate) fn hook() -> FrameHook {
    Arc::new(|tab, frame| {
        post_to_ui(move || crate::chrome::agent_frame(tab, frame));
    })
}

/// Turns frames on or off, in the broker and in every window. Off drops every
/// frame and video kept so far.
pub(crate) fn apply(on: bool) {
    FRAMES.store(on, Ordering::Relaxed);
    crate::chrome::with_every_window(move |chrome| chrome.set_replay_frames(on));
}

/// Deletes this profile's replay videos, so none outlives a run, even one that
/// crashed. Call at launch and at quit, from the browser process only.
pub(crate) fn remove_videos() {
    let dir = tandem_core::paths::replay_dir(&tandem_core::paths::default_profile_dir());
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => tracing::debug!("replay videos removed"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(%error, "could not remove the replay videos"),
    }
}
