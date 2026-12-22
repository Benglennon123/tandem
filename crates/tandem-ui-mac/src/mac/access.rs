//! VoiceOver in the chrome: puts `model::access` on the views, turns VoiceOver's
//! press into the click the mouse would make, and says announcements.
//!
//! The chrome draws its controls as layer-backed [`Surface`]s, and one
//! [`EventView`] per part takes every click and works out what was hit. So a
//! surface that is one control answers VoiceOver's press by sending its
//! [`EventView`] a click at the control's spot. Every action then runs exactly
//! the code a click runs, with no second path to keep in step.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{Message as _, msg_send};
use objc2_app_kit::{
    NSAccessibilityAnnouncementKey, NSAccessibilityAnnouncementRequestedNotification,
    NSAccessibilityButtonRole, NSAccessibilityDisclosureTriangleRole,
    NSAccessibilityPostNotificationWithUserInfo, NSAccessibilityPriorityKey,
    NSAccessibilityPriorityLevel, NSAccessibilityRadioButtonRole, NSAccessibilityTabButtonSubrole,
    NSView,
};
use objc2_foundation::{NSDictionary, NSNumber, NSPoint, NSString};

use super::views::{EventView, Pointer, PressAt, Surface, ViewEvent};
use crate::model::access::announce::Urgency;
use crate::model::access::{Access, Role};

/// Makes `view` one control to VoiceOver, described by `access`, pressed at `at`.
/// Cheap to call on every render: it touches AppKit only when something changed.
pub(crate) fn apply(view: &Surface, access: &Access, at: PressAt) {
    view.set_press(Some(at));
    if !view.swap_access(Some(access)) {
        return;
    }
    // SAFETY: reading immutable framework constants.
    let (role, subrole) = unsafe {
        match access.role {
            Role::Button => (NSAccessibilityButtonRole, None),
            Role::Tab => (
                NSAccessibilityRadioButtonRole,
                Some(NSAccessibilityTabButtonSubrole),
            ),
            Role::Disclosure => (NSAccessibilityDisclosureTriangleRole, None),
        }
    };
    let label = NSString::from_str(&access.label);
    let help = access.help.as_deref().map(NSString::from_str);
    // A tab's value is whether it shows, a disclosure's whether it is open.
    let value = match access.role {
        Role::Button => None,
        Role::Tab => Some(NSNumber::new_bool(access.selected)),
        Role::Disclosure => Some(NSNumber::new_bool(access.expanded)),
    };
    // SAFETY: NSAccessibility setters every view has, each with the type it takes.
    unsafe {
        let () = msg_send![view, setAccessibilityElement: true];
        let () = msg_send![view, setAccessibilityRole: role];
        let () = msg_send![view, setAccessibilitySubrole: subrole];
        let () = msg_send![view, setAccessibilityLabel: &*label];
        let () = msg_send![view, setAccessibilityHelp: help.as_deref()];
        let () =
            msg_send![view, setAccessibilityValue: value.as_deref().map(|v| -> &AnyObject { v })];
        let () = msg_send![view, setAccessibilitySelected: access.selected];
        let () = msg_send![view, setAccessibilityExpanded: access.expanded];
    }
}

/// Makes `view` a plain view to VoiceOver again, as when its control hides.
pub(crate) fn clear(view: &Surface) {
    view.set_press(None);
    if view.swap_access(None) {
        // SAFETY: an NSAccessibility setter every view has, with the BOOL it takes.
        let () = unsafe { msg_send![view, setAccessibilityElement: false] };
    }
}

/// Clicks `at`, in `view`'s coordinates, through the [`EventView`] that holds it:
/// a press and release, or a secondary click for the menu. False when no
/// [`EventView`] holds it or nothing took the click.
pub(crate) fn click(view: &NSView, at: NSPoint, secondary: bool) -> bool {
    let Some(target) = event_view_above(view) else {
        return false;
    };
    let p = target.convertPoint_fromView(at, Some(view));
    let event = |kind, clicks| ViewEvent::Pointer {
        kind,
        x: p.x,
        y: p.y,
        clicks,
    };
    if secondary {
        return target.send(event(Pointer::Secondary, 0));
    }
    let pressed = target.send(event(Pointer::Down, 1));
    target.send(event(Pointer::Up, 0));
    pressed
}

/// The nearest [`EventView`] at or above `view`.
pub(crate) fn event_view_above(view: &NSView) -> Option<Retained<EventView>> {
    let mut at: Option<Retained<NSView>> = Some(view.retain());
    while let Some(v) = at {
        // SAFETY: reads the view's own superview on the main thread.
        let up = unsafe { v.superview() };
        if let Ok(found) = v.downcast::<EventView>() {
            return Some(found);
        }
        at = up;
    }
    None
}

/// Asks VoiceOver to say `words`, from `element`. `urgency` says whether it cuts
/// in or waits its turn. `None` leaves it to VoiceOver, as for the command bar's
/// highlighted row. Nothing happens while VoiceOver is off.
pub(crate) fn announce(element: &NSView, words: &str, urgency: Option<Urgency>) {
    let words = NSString::from_str(words);
    let value: &AnyObject = &words;
    let priority = urgency.map(|u| {
        NSNumber::new_isize(match u {
            Urgency::Now => NSAccessibilityPriorityLevel::High.0,
            Urgency::Polite => NSAccessibilityPriorityLevel::Medium.0,
        })
    });
    // SAFETY: the keys are AppKit's announcement and priority keys, whose values
    // are a string and a number.
    let info = unsafe {
        match &priority {
            Some(p) => NSDictionary::from_slices(
                &[NSAccessibilityAnnouncementKey, NSAccessibilityPriorityKey],
                &[value, p as &AnyObject],
            ),
            None => NSDictionary::from_slices(&[NSAccessibilityAnnouncementKey], &[value]),
        }
    };
    // SAFETY: the element is a live view, and the notification and its user
    // info are the ones AppKit documents for an announcement.
    unsafe {
        NSAccessibilityPostNotificationWithUserInfo(
            element,
            NSAccessibilityAnnouncementRequestedNotification,
            Some(&info),
        );
    }
}

/// Names a native control for VoiceOver, where its own words do not say enough.
pub(super) fn name(control: &NSView, label: &str) {
    let label = NSString::from_str(label);
    // SAFETY: an NSAccessibility setter every view has, taking a string.
    let () = unsafe { msg_send![control, setAccessibilityLabel: &*label] };
}
