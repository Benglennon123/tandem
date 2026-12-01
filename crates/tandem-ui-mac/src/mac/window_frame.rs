//! Where the first browser window opens, and remembering where the human left it.
//!
//! The choice is `model::windows::first_frame`. AppKit keeps the frame in the
//! app's defaults under one autosave name, and saves it on every move and resize.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::model::layout::Rect;
use crate::model::windows::{BENCH_WINDOW_ENV, first_frame, parse_size, sized_frame};

/// The name AppKit saves the first window's frame under.
const AUTOSAVE_NAME: &str = "tandem main window";

/// Places the first window of a launch: on its saved frame if that is still on
/// screen, else filling the visible screen. Then AppKit saves it from now on.
pub(super) fn place_first_window(mtm: MainThreadMarker, window: &NSWindow) {
    let name = NSString::from_str(AUTOSAVE_NAME);
    let saved = window
        .setFrameUsingName(&name)
        .then(|| rect(window.frame()));
    let Some(screen) = window.screen().or_else(|| NSScreen::mainScreen(mtm)) else {
        tracing::warn!("no screen to place the window on");
        return;
    };
    let visible = rect(screen.visibleFrame());
    // The memory benchmark gives every browser the same window, and keeps it out
    // of the saved frame.
    if let Some(size) = std::env::var(BENCH_WINDOW_ENV)
        .ok()
        .and_then(|v| parse_size(&v))
    {
        window.setFrame_display(ns(sized_frame(size, visible)), false);
        return;
    }
    let frame = first_frame(saved, visible);
    tracing::debug!(restored = saved.is_some(), ?frame, "first window placed");
    window.setFrame_display(ns(frame), false);
    if !window.setFrameAutosaveName(&name) {
        tracing::warn!("window frame will not be remembered");
    }
    // Setting the name can apply the saved frame again. Keep the checked one.
    window.setFrame_display(ns(frame), false);
}

fn rect(r: NSRect) -> Rect {
    Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
}

fn ns(r: Rect) -> NSRect {
    NSRect::new(NSPoint::new(r.x, r.y), NSSize::new(r.width, r.height))
}
