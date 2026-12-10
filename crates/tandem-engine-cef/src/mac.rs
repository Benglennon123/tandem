//! The `NSApplication` subclass CEF needs on macOS.
//!
//! Chromium checks that `NSApp` implements `CefAppProtocol`, so it can tell when it is
//! inside `sendEvent:`. It also needs `terminate:` to close browsers and leave the run
//! loop, instead of calling `exit()` as Cocoa does by default.

use std::cell::Cell;

use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, define_class, extern_methods, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObjectProtocol},
};
use objc2_app_kit::{NSApp, NSApplication, NSEvent, NSModalResponseAbort};

/// Instance variables of [`TandemApplication`].
#[derive(Default)]
struct TandemApplicationIvars {
    handling_send_event: Cell<Bool>,
}

define_class!(
    // SAFETY: NSApplication may be subclassed. We add no Drop impl and override only
    // methods whose signatures match AppKit and the CEF protocols.
    #[unsafe(super(NSApplication))]
    #[ivars = TandemApplicationIvars]
    struct TandemApplication;

    impl TandemApplication {
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            if crate::popup::handle_close_key(event) {
                return;
            }
            let was_sending = self.ivars().handling_send_event.get();
            self.ivars().handling_send_event.set(Bool::YES);
            crate::input_watch::dispatch(event, || {
                // SAFETY: forwards to NSApplication's own sendEvent: with the same argument.
                let _: () = unsafe { msg_send![super(self), sendEvent: event] };
            });
            self.ivars().handling_send_event.set(was_sending);
        }

        /// Cmd+Q and the dock's Quit. Close browsers so Chromium shuts down in order.
        /// Before Chromium starts only the key's message can be up. Ending it quits.
        #[unsafe(method(terminate:))]
        fn terminate(&self, _sender: Option<&AnyObject>) {
            if !crate::startup::chromium_started() {
                self.stopModalWithCode(NSModalResponseAbort);
                return;
            }
            crate::browsers::close_all_browsers();
        }
    }

    unsafe impl CrAppControlProtocol for TandemApplication {
        #[unsafe(method(setHandlingSendEvent:))]
        fn set_handling_send_event(&self, handling: Bool) {
            self.ivars().handling_send_event.set(handling);
        }
    }

    unsafe impl CrAppProtocol for TandemApplication {
        #[unsafe(method(isHandlingSendEvent))]
        fn is_handling_send_event(&self) -> Bool {
            self.ivars().handling_send_event.get()
        }
    }

    unsafe impl CefAppProtocol for TandemApplication {}
);

impl TandemApplication {
    extern_methods!(
        #[unsafe(method(sharedApplication))]
        fn shared_application() -> Retained<Self>;
    );
}

/// Makes `NSApp` a [`TandemApplication`]. Call first thing on the main thread.
pub(crate) fn init_application() {
    let _ = TandemApplication::shared_application();
    let is_ours = MainThreadMarker::new()
        .map(|mtm| NSApp(mtm).isKindOfClass(TandemApplication::class()))
        .unwrap_or(false);
    if !is_ours {
        tracing::error!("NSApp was created before tandem could install its subclass");
    }
}
