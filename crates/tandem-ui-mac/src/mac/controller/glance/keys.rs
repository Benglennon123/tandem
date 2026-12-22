//! Glance's keys: Escape dismisses, Command-Return opens it as a tab.
//!
//! The preview's page holds focus, so these never reach a menu. An app-local key
//! monitor runs only while a Glance is open and takes just these two keys for this
//! window. Every other key passes on to the page unchanged. Quick windows watch
//! Command-Return the same way, through [`monitor`].

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags};

use super::super::{ChromeController, State};

/// Escape's virtual key code.
pub(in crate::mac::controller) const ESCAPE: u16 = 53;
/// Return's virtual key code.
pub(in crate::mac::controller) const RETURN: u16 = 36;
/// The keypad's Enter key.
pub(in crate::mac::controller) const ENTER: u16 = 76;

/// What a key does to an open Glance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GlanceKey {
    /// Close the preview.
    Dismiss,
    /// Turn the preview into a tab.
    Promote,
}

/// The Glance action for a key code with its modifiers, if it has one.
pub(super) fn glance_key(code: u16, command: bool, others: bool) -> Option<GlanceKey> {
    match (code, command, others) {
        (ESCAPE, false, false) => Some(GlanceKey::Dismiss),
        (RETURN | ENTER, true, false) => Some(GlanceKey::Promote),
        _ => None,
    }
}

/// A running key monitor. Dropping it stops the monitor.
pub(in crate::mac::controller) struct KeyMonitor(Retained<AnyObject>);

impl From<Retained<AnyObject>> for KeyMonitor {
    /// Takes a monitor from `addLocalMonitorForEventsMatchingMask:handler:`.
    fn from(monitor: Retained<AnyObject>) -> Self {
        Self(monitor)
    }
}

impl Drop for KeyMonitor {
    fn drop(&mut self) {
        // SAFETY: the object came from `addLocalMonitorForEventsMatchingMask:handler:`
        // and is removed exactly once.
        unsafe { NSEvent::removeMonitor(&self.0) };
    }
}

/// What a key press holds, for a monitor to decide on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::mac::controller) struct KeyPress {
    /// The virtual key code.
    pub(in crate::mac::controller) code: u16,
    /// Command is down.
    pub(in crate::mac::controller) command: bool,
    /// Shift, Option or Control is down.
    pub(in crate::mac::controller) others: bool,
}

/// Starts an app-local key monitor. `take` sees each key press with its event
/// and returns true to keep it from going further.
pub(in crate::mac::controller) fn monitor(
    take: impl Fn(&NSEvent, KeyPress) -> bool + 'static,
) -> Option<KeyMonitor> {
    let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit passes a valid event that outlives this call.
        let ev = unsafe { event.as_ref() };
        let flags = ev
            .modifierFlags()
            .intersection(NSEventModifierFlags::DeviceIndependentFlagsMask);
        let press = KeyPress {
            code: ev.keyCode(),
            command: flags.contains(NSEventModifierFlags::Command),
            others: flags.intersects(
                NSEventModifierFlags::Shift
                    | NSEventModifierFlags::Option
                    | NSEventModifierFlags::Control,
            ),
        };
        if take(ev, press) {
            std::ptr::null_mut()
        } else {
            event.as_ptr()
        }
    });
    // SAFETY: the handler returns the event it was given or null, both allowed.
    let monitor = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler)
    };
    monitor.map(KeyMonitor)
}

/// Starts watching key presses for the open Glance in `controller`'s window.
pub(super) fn watch(controller: &Weak<ChromeController>) -> Option<KeyMonitor> {
    let controller = controller.clone();
    let monitor = monitor(move |ev, press| {
        glance_key(press.code, press.command, press.others).is_some_and(|key| {
            controller
                .load()
                .and_then(|c| c.with_state(|s| s.glance_key(ev, key)))
                .unwrap_or(false)
        })
    });
    if monitor.is_none() {
        tracing::warn!("cannot watch keys for glance. use its buttons");
    }
    monitor
}

impl State {
    /// Runs a Glance key if `event` is for this window and nothing else wants it.
    fn glance_key(&mut self, event: &NSEvent, key: GlanceKey) -> bool {
        let ours = event.window(self.mtm).is_some_and(|w| w == self.ui.window);
        if !ours || !self.glance.glances.is_open() || self.command.is_open() {
            return false;
        }
        match key {
            GlanceKey::Dismiss => self.dismiss_glance(),
            GlanceKey::Promote => self.promote_glance(),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_dismisses_and_command_return_promotes() {
        assert_eq!(glance_key(ESCAPE, false, false), Some(GlanceKey::Dismiss));
        assert_eq!(glance_key(RETURN, true, false), Some(GlanceKey::Promote));
        assert_eq!(glance_key(ENTER, true, false), Some(GlanceKey::Promote));
    }

    #[test]
    fn other_keys_pass_through() {
        assert_eq!(glance_key(RETURN, false, false), None);
        assert_eq!(glance_key(ESCAPE, true, false), None);
        assert_eq!(glance_key(ESCAPE, false, true), None);
        assert_eq!(glance_key(RETURN, true, true), None);
        assert_eq!(glance_key(0, false, false), None);
    }
}
