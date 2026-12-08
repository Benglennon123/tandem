//! Two-finger swipe back and forward, with the page it goes to drawn in under
//! the finger. Behind `TANDEM_GHOST_HISTORY`, and only with tandem's CEF patch
//! 0008, which hands the swipe to the app when Chromium runs with
//! `--tandem-history-swipe`. Without the patch nothing is heard and the swipe
//! does what Chromium does.
//!
//! The picture is the entry's ghost (see [`crate::ghost_history`]). When the
//! swipe goes, the tab steps through the chrome as its buttons do, so a deep
//! step keeps its picture until the page paints. Everything runs on the main
//! thread.

use std::cell::RefCell;

use objc2::MainThreadOnly as _;
use objc2_app_kit::NSView;
use tandem_core::TabId;
use tandem_ui_mac::mac::{SwipeVeil, SwipeWatch, watch_history_swipes};
use tandem_ui_mac::model::Command;
use tandem_ui_mac::model::ghost_history::swipe::{Phase, Swipe};

thread_local! {
    static WATCH: RefCell<Option<SwipeWatch>> = const { RefCell::new(None) };
    /// The swipe under way: its tab, and its picture if one fits.
    static SWIPE: RefCell<Option<(TabId, Option<SwipeVeil>)>> = const { RefCell::new(None) };
}

/// Starts hearing swipes, once, if ghost history is on.
pub(crate) fn start() {
    if !crate::ghost_history::on() {
        return;
    }
    WATCH.with(|w| {
        let mut watch = w.borrow_mut();
        if watch.is_none() {
            *watch = Some(watch_history_swipes(heard));
        }
    });
}

/// A swipe over `view`, a page's own view, reached `swipe`.
fn heard(view: &NSView, swipe: Swipe) {
    match swipe.phase {
        Phase::Began => {
            let Some(tab) = crate::ghost_history::tab_of(view) else {
                return;
            };
            let veil = crate::ghost_history::step_picture(tab, swipe.forward)
                .map(|(image, page)| SwipeVeil::new(page.mtm(), &page, &image, swipe.forward));
            tracing::debug!(%tab, forward = swipe.forward, picture = veil.is_some(), "history swipe began");
            let old = SWIPE.with(|s| s.borrow_mut().replace((tab, veil)));
            if let Some((_, Some(veil))) = old {
                veil.remove();
            }
        }
        Phase::Progress => SWIPE.with(|s| {
            if let Some((_, Some(veil))) = s.borrow().as_ref() {
                veil.set_progress(swipe.progress);
            }
        }),
        Phase::Navigate => {
            let Some((tab, veil)) = SWIPE.with(|s| s.borrow_mut().take()) else {
                return;
            };
            tracing::debug!(%tab, forward = swipe.forward, "history swipe went");
            let command = if swipe.forward {
                Command::Forward
            } else {
                Command::Back
            };
            // The step covers the page with the whole picture, in this frame.
            crate::chrome::with_tab(tab, |chrome| chrome.perform(command));
            if let Some(veil) = veil {
                veil.remove();
            }
        }
        Phase::Ended => {
            if let Some((_, Some(veil))) = SWIPE.with(|s| s.borrow_mut().take()) {
                veil.cancel();
            }
        }
    }
}
