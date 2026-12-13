//! Web pages for VoiceOver.
//!
//! CEF leaves Chromium's own accessibility off until the app turns it on, so
//! without this every page reads as nothing to VoiceOver. VoiceOver says it is
//! there by setting `AXEnhancedUserInterface` on the app, which
//! [`crate::mac`]'s application class passes to [`set`]. Other assistive apps
//! set `AXManualAccessibility`, as they do for Chrome. A screen reader already
//! running at launch is read from `NSWorkspace` when the first browser arrives.
//!
//! Off again means CEF's default, never its disabled state: agents read pages
//! through Chromium's accessibility tree over DevTools, and disabled would take
//! that away from them.

use std::sync::atomic::{AtomicBool, Ordering};

use cef::*;
use objc2_app_kit::NSWorkspace;

/// True while a screen reader asked for page accessibility.
static ON: AtomicBool = AtomicBool::new(false);
/// True once `NSWorkspace` was asked whether VoiceOver was already running.
static CHECKED: AtomicBool = AtomicBool::new(false);

/// The attributes assistive apps set on the app to ask for accessibility.
pub(crate) const ASKING_ATTRIBUTES: [&str; 2] =
    ["AXEnhancedUserInterface", "AXManualAccessibility"];

/// A screen reader started or stopped. Turns page accessibility on or back to
/// CEF's default in every live browser. Call on the UI thread.
pub(crate) fn set(on: bool) {
    CHECKED.store(true, Ordering::SeqCst);
    if ON.swap(on, Ordering::SeqCst) == on {
        return;
    }
    tracing::info!(on, "screen reader");
    for browser in crate::browsers::all() {
        apply(&browser, on);
    }
}

/// A browser was made. Gives it page accessibility if a screen reader runs.
/// Call on the UI thread.
pub(crate) fn arrived(browser: &Browser) {
    if !CHECKED.swap(true, Ordering::SeqCst) && NSWorkspace::sharedWorkspace().isVoiceOverEnabled()
    {
        tracing::info!("voiceover was running at launch");
        ON.store(true, Ordering::SeqCst);
    }
    if ON.load(Ordering::SeqCst) {
        apply(browser, true);
    }
}

fn apply(browser: &Browser, on: bool) {
    let Some(host) = browser.host() else { return };
    let state = if on {
        sys::cef_state_t::STATE_ENABLED
    } else {
        sys::cef_state_t::STATE_DEFAULT
    };
    host.set_accessibility_state(State::from(state));
}
