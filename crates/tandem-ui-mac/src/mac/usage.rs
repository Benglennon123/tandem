//! Usage telemetry from the chrome: which feature, and how the human asked.
//!
//! The words sent are in `tandem_telemetry::Via` and `Feature`. Nothing about
//! the page or the tab is.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEventType};
use tandem_telemetry::{Event, Feature, Via};

/// How the event being handled now came in: a key, the pointer, a swipe or
/// something else, such as another app.
pub(crate) fn via_now(mtm: MainThreadMarker) -> Via {
    let Some(event) = NSApplication::sharedApplication(mtm).currentEvent() else {
        return Via::Other;
    };
    via_of(event.r#type())
}

/// How a menu item ran: by its shortcut, or picked with the pointer.
pub(crate) fn via_menu(mtm: MainThreadMarker) -> Via {
    match via_now(mtm) {
        Via::Keyboard => Via::Keyboard,
        _ => Via::Menu,
    }
}

fn via_of(kind: NSEventType) -> Via {
    match kind {
        NSEventType::KeyDown | NSEventType::KeyUp | NSEventType::FlagsChanged => Via::Keyboard,
        NSEventType::LeftMouseDown
        | NSEventType::LeftMouseUp
        | NSEventType::RightMouseDown
        | NSEventType::RightMouseUp
        | NSEventType::OtherMouseDown
        | NSEventType::OtherMouseUp => Via::Mouse,
        NSEventType::ScrollWheel | NSEventType::Swipe | NSEventType::Gesture => Via::Swipe,
        _ => Via::Other,
    }
}

/// Records that the human used `feature`, asked for as the current event says.
pub(crate) fn feature(mtm: MainThreadMarker, feature: Feature) {
    feature_via(feature, via_now(mtm));
}

/// Records that `feature` was used, asked for by `via`.
pub(crate) fn feature_via(feature: Feature, via: Via) {
    tandem_telemetry::record(Event::FeatureUsed { feature, via });
}
