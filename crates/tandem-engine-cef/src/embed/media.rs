//! Media glue: HTML fullscreen, the audio watcher and muting. The watcher itself
//! lives in [`crate::media`].

use super::*;
use crate::media::{self, Audible};

/// Which frames of the page showing now play sound.
pub(super) type PageAudio = Arc<Mutex<Audible>>;

impl LiveBrowser {
    /// Mutes or unmutes every sound the page plays.
    pub fn set_audio_muted(&self, muted: bool) {
        if let Some(host) = self.browser.host() {
            host.set_audio_muted(i32::from(muted));
        }
    }

    /// Asks the page to leave HTML fullscreen. It reports
    /// [`PageEvent::Fullscreen`]`(false)` when it has.
    pub fn exit_fullscreen(&self) {
        if let Some(host) = self.browser.host() {
            host.exit_fullscreen(1);
        }
    }
}

/// Runs the media watcher in a frame that finished loading.
pub(super) fn watch_media(frame: &Frame) {
    let id = CefString::from(&frame.identifier()).to_string();
    match media::watcher_script(&id, media::marker()) {
        Some(script) => frame.execute_java_script(Some(&CefString::from(script.as_str())), None, 0),
        None => tracing::debug!(frame = id, "media watcher skipped: unexpected frame id"),
    }
}

/// Reads a console message. Returns true if it came from the watcher, after
/// reporting any change in whether the page plays sound.
pub(super) fn audio_message(audible: &PageAudio, events: &PageEvents, message: &str) -> bool {
    let Some((frame, on)) = media::parse_message(message, media::marker()) else {
        return false;
    };
    let changed = audible
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .set(frame, on);
    if let Some(playing) = changed {
        events(PageEvent::Audio(playing));
    }
    true
}

/// Reads a console message. Returns true if it was a DRM event from the watcher,
/// after logging it under `tandem::drm` and reporting one that stops playback.
pub(super) fn drm_message(events: &PageEvents, message: &str) -> bool {
    let Some(event) = crate::drm::parse_event(message, media::marker()) else {
        return false;
    };
    tracing::info!(
        target: "tandem::drm",
        frame = event.frame,
        kind = event.kind,
        detail = %event.detail,
        "page drm event"
    );
    if event.blocks_playback() {
        events(PageEvent::ProtectedMediaRefused);
    }
    true
}

/// The main frame moved to a new page. Its sound stopped with it.
pub(super) fn page_changed(audible: &PageAudio, events: &PageEvents) {
    let silenced = audible
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
    if let Some(playing) = silenced {
        events(PageEvent::Audio(playing));
    }
}
