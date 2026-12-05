//! The browser window class.
//!
//! A plain `NSWindow` that can still become key and main without a title bar.
//! A fullscreen page makes the window borderless while it covers the screen,
//! and AppKit would otherwise send its keys, Esc among them, nowhere.
//!
//! Whole screen, which covers the display past a camera notch, goes to the
//! window's delegate when it runs it. In whole screen, full screen's own keys
//! and menu item leave it.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSMenuItem, NSResponder, NSWindow, NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{NSObject, NSRect, NSString};

define_class!(
    // SAFETY: NSWindow may be subclassed. The overrides match NSWindow's own
    // signatures. They return constants or forward to the delegate, only to
    // selectors it answers to.
    #[unsafe(super(NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemBrowserWindow"]
    pub(crate) struct BrowserWindow;

    impl BrowserWindow {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            true
        }

        /// A borderless window has no close button, so AppKit would only beep.
        /// It closes as a titled one would.
        #[unsafe(method(performClose:))]
        fn perform_close(&self, sender: Option<&AnyObject>) {
            if self.styleMask().contains(NSWindowStyleMask::Titled) {
                // SAFETY: NSWindow's own method, with its own argument.
                unsafe { msg_send![super(self), performClose: sender] }
            } else {
                self.close();
            }
        }

        #[unsafe(method(toggleFullScreen:))]
        fn toggle_full_screen(&self, sender: Option<&AnyObject>) {
            match self.whole_screen().filter(|(_, whole)| *whole) {
                // SAFETY: the delegate answers to this selector, checked in
                // `whole_screen`.
                Some((d, _)) => unsafe { msg_send![&*d, toggleWholeScreen: sender] },
                // SAFETY: NSWindow's own method, with its own argument.
                None => unsafe { msg_send![super(self), toggleFullScreen: sender] },
            }
        }

        #[unsafe(method(toggleWholeScreen:))]
        fn toggle_whole_screen(&self, sender: Option<&AnyObject>) {
            if let Some((d, _)) = self.whole_screen() {
                // SAFETY: the delegate answers to this selector, checked in
                // `whole_screen`.
                unsafe { msg_send![&*d, toggleWholeScreen: sender] }
            }
        }

        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            let action = item.action();
            let native = self.styleMask().contains(NSWindowStyleMask::FullScreen);
            match self.whole_screen() {
                Some((_, whole)) if action == Some(sel!(toggleWholeScreen:)) => {
                    let title = if whole {
                        "Exit Whole Screen"
                    } else {
                        "Enter Whole Screen"
                    };
                    item.setTitle(&NSString::from_str(title));
                    !native
                }
                Some((_, true)) if action == Some(sel!(toggleFullScreen:)) => {
                    item.setTitle(&NSString::from_str("Exit Full Screen"));
                    true
                }
                // SAFETY: NSWindow's own method, with its own argument.
                _ => unsafe { msg_send![super(self), validateMenuItem: item] },
            }
        }
    }

    unsafe impl NSObjectProtocol for BrowserWindow {}
);

impl BrowserWindow {
    /// The delegate, if it runs whole screen, and whether the window is in it.
    fn whole_screen(&self) -> Option<(Retained<ProtocolObject<dyn NSWindowDelegate>>, bool)> {
        let d = self.delegate().filter(|d| {
            d.respondsToSelector(sel!(toggleWholeScreen:))
                && d.respondsToSelector(sel!(fillsScreen))
        })?;
        // SAFETY: the delegate answers to this selector, checked above.
        let whole: bool = unsafe { msg_send![&*d, fillsScreen] };
        Some((d, whole))
    }

    /// Creates a browser window with `style`, its content `frame` in screen points.
    pub(crate) fn create(
        mtm: MainThreadMarker,
        frame: NSRect,
        style: NSWindowStyleMask,
    ) -> Retained<NSWindow> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSWindow's designated initializer, with valid arguments.
        let this: Retained<Self> = unsafe {
            msg_send![
                super(this),
                initWithContentRect: frame,
                styleMask: style,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        };
        Retained::into_super(this)
    }
}
