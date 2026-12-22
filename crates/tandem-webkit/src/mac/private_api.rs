//! The two things WebKit offers only through private methods: whether a page plays
//! sound, and muting it. Each is checked before use, so a macOS without one loses the
//! tab's speaker and nothing else.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol as _};
use objc2::{msg_send, sel};
use objc2_web_kit::WKWebView;

/// The key to observe for sound.
pub(super) const PLAYING_AUDIO: &str = "_isPlayingAudio";

/// `_WKMediaMutedState`'s bit for sound the page plays.
const AUDIO_MUTED: usize = 1;

/// True if the page's sound can be observed.
pub(super) fn reports_audio(web: &WKWebView) -> bool {
    web.respondsToSelector(sel!(_isPlayingAudio))
}

/// True while the page plays sound, muted or not.
pub(super) fn plays_audio(web: &WKWebView) -> bool {
    if !reports_audio(web) {
        return false;
    }
    // SAFETY: the method exists and returns BOOL.
    unsafe { msg_send![web, _isPlayingAudio] }
}

/// Mutes or unmutes everything the page plays.
pub(super) fn set_muted(web: &WKWebView, muted: bool) {
    if !web.respondsToSelector(sel!(_setPageMuted:)) {
        tracing::warn!("webkit cannot mute this page");
        return;
    }
    let state = if muted { AUDIO_MUTED } else { 0 };
    // SAFETY: the method exists and takes an NSUInteger option set.
    let () = unsafe { msg_send![web, _setPageMuted: state] };
}

/// Safari's version, from the app on this Mac.
pub(super) fn safari_version() -> Option<String> {
    let path = objc2_foundation::NSString::from_str("/Applications/Safari.app");
    let bundle = objc2_foundation::NSBundle::bundleWithPath(&path)?;
    let key = objc2_foundation::NSString::from_str("CFBundleShortVersionString");
    let value: Retained<AnyObject> = bundle.objectForInfoDictionaryKey(&key)?;
    value
        .downcast::<objc2_foundation::NSString>()
        .ok()
        .map(|version| version.to_string())
}
