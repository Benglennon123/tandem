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
use objc2_app_kit::{
    NSApp, NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSModalResponseAbort,
};
use objc2_foundation::{NSPoint, NSString};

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
                tracing::info!("asked to quit before chromium started");
                self.stopModalWithCode(NSModalResponseAbort);
                // The modal loop looks only after an event, and a quit is not one.
                if let Some(event) = wake_event() {
                    self.postEvent_atStart(&event, false);
                }
                return;
            }
            crate::browsers::close_all_browsers();
        }

        /// VoiceOver, and other assistive apps, ask for accessibility by setting an
        /// attribute on the app. Chromium's page accessibility follows it.
        #[unsafe(method(accessibilitySetValue:forAttribute:))]
        fn accessibility_set_value(&self, value: Option<&AnyObject>, attribute: &NSString) {
            let asking = crate::screen_reader::ASKING_ATTRIBUTES
                .iter()
                .any(|a| attribute.to_string() == *a);
            if asking {
                // SAFETY: assistive apps set these attributes to an NSNumber, which
                // answers boolValue. A missing value reads as off.
                let on: bool = value.is_some_and(|v| unsafe { msg_send![v, boolValue] });
                crate::screen_reader::set(on);
            }
            // SAFETY: forwards to NSApplication's own setter with the same arguments.
            let _: () =
                unsafe { msg_send![super(self), accessibilitySetValue: value, forAttribute: attribute] };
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

/// An event that does nothing but wake the event loop.
fn wake_event() -> Option<Retained<NSEvent>> {
    NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined,
        NSPoint::ZERO,
        NSEventModifierFlags::empty(),
        0.0,
        0,
        None,
        0,
        0,
        0,
    )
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
