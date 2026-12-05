//! Command and Command Return while the bar is open. Holding Command shows the
//! highlighted row's second action. Command Return runs it.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags, NSEventType};

use super::super::glance::keys::{ENTER, KeyMonitor, RETURN};
use super::super::*;

/// Starts watching Command for the bar in `controller`'s window.
pub(super) fn watch(controller: &Weak<ChromeController>) -> Option<KeyMonitor> {
    let controller = controller.clone();
    let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit passes a valid event that outlives this call.
        let ev = unsafe { event.as_ref() };
        let flags = ev
            .modifierFlags()
            .intersection(NSEventModifierFlags::DeviceIndependentFlagsMask);
        let command = flags.contains(NSEventModifierFlags::Command);
        let others = flags.intersects(
            NSEventModifierFlags::Shift
                | NSEventModifierFlags::Option
                | NSEventModifierFlags::Control,
        );
        let taken = controller
            .load()
            .and_then(|c| {
                c.with_state(|s| {
                    if ev.r#type() == NSEventType::FlagsChanged {
                        s.command_held(ev, command && !others);
                        false
                    } else {
                        let code = ev.keyCode();
                        command
                            && !others
                            && (code == RETURN || code == ENTER)
                            && s.command_alternate(ev)
                    }
                })
            })
            .unwrap_or(false);
        if taken {
            std::ptr::null_mut()
        } else {
            event.as_ptr()
        }
    });
    // SAFETY: the handler returns the event it was given or null, both allowed.
    let monitor = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(
            NSEventMask::KeyDown | NSEventMask::FlagsChanged,
            &handler,
        )
    };
    if monitor.is_none() {
        tracing::warn!("cannot watch command for the command bar");
    }
    monitor.map(KeyMonitor::from)
}

impl State {
    /// Command went down or up while the bar is open in this window.
    fn command_held(&mut self, event: &NSEvent, held: bool) {
        let ours = event.window(self.mtm).is_some_and(|w| w == self.ui.window);
        if !ours || !self.command.is_open() || self.ui.command.alt == held {
            return;
        }
        self.ui.command.alt = held;
        self.render(0.0);
    }

    /// Runs the highlighted row's second action. False when it has none, so
    /// Command Return goes on as usual.
    fn command_alternate(&mut self, event: &NSEvent) -> bool {
        let ours = event.window(self.mtm).is_some_and(|w| w == self.ui.window);
        if !ours || !self.command.is_open() {
            return false;
        }
        let Some(outcome) = self.command.choose_alternate() else {
            return false;
        };
        self.apply_outcome(outcome);
        self.render(ROWS_DURATION);
        true
    }
}
