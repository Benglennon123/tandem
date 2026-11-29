//! The browser window class.
//!
//! A plain `NSWindow` that can still become key and main without a title bar.
//! A fullscreen page makes the window borderless while it covers the screen,
//! and AppKit would otherwise send its keys, Esc among them, nowhere.

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBackingStoreType, NSResponder, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSObject, NSRect};

define_class!(
    // SAFETY: NSWindow may be subclassed. The overrides match NSWindow's own
    // signatures and only return constants.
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
    }

    unsafe impl NSObjectProtocol for BrowserWindow {}
);

impl BrowserWindow {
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
