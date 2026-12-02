//! Listens for the keys of a new shortcut, ahead of the menu bar.
//!
//! An app-local key monitor runs only while an action records. It sees every
//! key press before the menu's key equivalents, so ⌘T records instead of
//! opening a tab, and it swallows each press it takes.

use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags};

use crate::mac::main_queue;
use crate::model::keys::{KeyBinding, Modifiers};

/// A running key monitor. Dropping it stops the monitor.
pub(super) struct Recorder(Retained<AnyObject>);

impl Drop for Recorder {
    fn drop(&mut self) {
        // SAFETY: the object came from `addLocalMonitorForEventsMatchingMask:handler:`
        // and is removed exactly once.
        unsafe { NSEvent::removeMonitor(&self.0) };
    }
}

/// The modifiers held in `flags`.
fn modifiers(flags: NSEventModifierFlags) -> Modifiers {
    Modifiers {
        command: flags.contains(NSEventModifierFlags::Command),
        shift: flags.contains(NSEventModifierFlags::Shift),
        control: flags.contains(NSEventModifierFlags::Control),
        option: flags.contains(NSEventModifierFlags::Option),
    }
}

/// The binding a key press makes, if it makes one.
fn binding(event: &NSEvent) -> Option<KeyBinding> {
    let flags = event.modifierFlags();
    // The key as it reads with no modifiers, in the current layout, so Shift [
    // records as [ with Shift, the way menus spell it.
    let characters = event
        .charactersByApplyingModifiers(NSEventModifierFlags::empty())
        .or_else(|| event.charactersIgnoringModifiers())?
        .to_string();
    KeyBinding::from_press(&characters, modifiers(flags))
}

/// Starts listening. While `wants` is true, every key down is swallowed, so
/// nothing reaches the menu or the page, and `take` gets each press that makes
/// a binding, just after the monitor returns, so it may stop the monitor.
pub(super) fn record(
    wants: impl Fn() -> bool + 'static,
    take: impl Fn(KeyBinding) + 'static,
) -> Option<Recorder> {
    let take = Rc::new(take);
    let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        if !wants() {
            return event.as_ptr();
        }
        // SAFETY: AppKit passes a valid event that outlives this call.
        let ev = unsafe { event.as_ref() };
        if !ev.isARepeat()
            && let Some(b) = binding(ev)
        {
            let take = Rc::clone(&take);
            main_queue::ticket(move |b| take(b)).complete(b);
        }
        std::ptr::null_mut()
    });
    // SAFETY: the handler returns the event it was given or null, both allowed.
    let monitor = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler)
    };
    if monitor.is_none() {
        tracing::warn!("cannot listen for shortcut keys");
    }
    monitor.map(Recorder)
}
