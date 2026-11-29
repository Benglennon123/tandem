//! The window covering its screen for a fullscreen page, on the current Space.
//!
//! While it covers the screen the window is borderless, so it has no rounded
//! corners, traffic lights or resize edges. It cannot go into native
//! fullscreen or move, its frame is not saved, and the Dock and menu bar step
//! aside. The menu bar comes back when the pointer reaches the top. Everything
//! changed here is kept, so leaving puts it back exactly.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplication, NSApplicationPresentationOptions, NSWindow, NSWindowCollectionBehavior,
    NSWindowStyleMask,
};
use objc2_foundation::{NSRect, NSString};

use crate::model::fullscreen::motion::Size;
use crate::model::layout::Rect;

/// The window as it was before it covered the screen, and the screen it covers.
pub(super) struct ScreenCover {
    /// The window's own frame, in screen points.
    pub(super) windowed: NSRect,
    /// The frame of the screen it covers.
    pub(super) screen: NSRect,
    /// Where the page sat on its sheet, in the window's content.
    pub(super) sheet: Rect,
    mask: NSWindowStyleMask,
    behavior: NSWindowCollectionBehavior,
    movable: bool,
    autosave: Retained<NSString>,
    options: NSApplicationPresentationOptions,
}

impl ScreenCover {
    /// Notes the window as it is now, about to cover the screen it is mostly
    /// on. `None` if it is on no screen.
    pub(super) fn take(mtm: MainThreadMarker, window: &NSWindow, sheet: Rect) -> Option<Self> {
        let screen = window.screen()?.frame();
        Some(Self {
            windowed: window.frame(),
            screen,
            sheet,
            mask: window.styleMask(),
            behavior: window.collectionBehavior(),
            movable: window.isMovable(),
            autosave: window.frameAutosaveName(),
            options: NSApplication::sharedApplication(mtm).presentationOptions(),
        })
    }

    /// Sizes of the window's own frame and of the screen, for the page to
    /// follow the window between them.
    pub(super) fn sizes(&self) -> (Size, Size) {
        (
            (self.windowed.size.width, self.windowed.size.height),
            (self.screen.size.width, self.screen.size.height),
        )
    }

    /// Readies the window to cover the screen: borderless, fixed, unsaved, with
    /// the Dock and menu bar out of the way. Its frame is the caller's to move.
    pub(super) fn cover(&self, mtm: MainThreadMarker, window: &NSWindow) {
        // Clear the name first, so no frame on the way is saved as yours.
        if !self.autosave.is_empty() {
            window.setFrameAutosaveName(&NSString::new());
        }
        window.setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::FullSizeContentView);
        let behavior = (self.behavior - NSWindowCollectionBehavior::FullScreenPrimary)
            | NSWindowCollectionBehavior::FullScreenNone;
        window.setCollectionBehavior(behavior);
        window.setMovable(false);
        NSApplication::sharedApplication(mtm).setPresentationOptions(
            NSApplicationPresentationOptions::HideDock
                | NSApplicationPresentationOptions::AutoHideMenuBar,
        );
    }

    /// Brings the Dock and menu bar back. Leaving does this first, so they
    /// return while the window shrinks.
    pub(super) fn release(&self, mtm: MainThreadMarker) {
        NSApplication::sharedApplication(mtm).setPresentationOptions(self.options);
    }

    /// Puts the window back as it was, on its own frame.
    pub(super) fn restore(&self, mtm: MainThreadMarker, window: &NSWindow) {
        self.release(mtm);
        window.setStyleMask(self.mask);
        window.setFrame_display(self.windowed, true);
        window.setCollectionBehavior(self.behavior);
        window.setMovable(self.movable);
        if !self.autosave.is_empty() {
            window.setFrameAutosaveName(&self.autosave);
            // Setting the name can apply the saved frame again. Keep this one.
            window.setFrame_display(self.windowed, true);
        }
    }
}
