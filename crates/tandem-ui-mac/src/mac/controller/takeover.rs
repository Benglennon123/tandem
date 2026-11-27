//! Watches the human's clicks and typing on an agent's page, so the human can take over.
//! The same monitor reports modifier changes, which end a Ctrl+Tab cycle.
//!
//! An app-local event monitor sees every mouse-down and key-down the window receives,
//! before AppKit dispatches it. Those are real human events. When an agent acts in a
//! CEF tab, CEF sends its input straight to the renderer and it never passes through
//! `NSApplication`, so the monitor cannot mistake it for the human.
//!
//! The monitor only reads events. It never consumes or changes them, so the page gets
//! the click or key as usual.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSView};

use super::{ChromeController, State};
use crate::mac::style::FADE_DURATION;
use crate::model::PageInput;

/// A running event monitor. Dropping it stops the monitor.
pub(crate) struct InputMonitor(Retained<AnyObject>);

impl Drop for InputMonitor {
    fn drop(&mut self) {
        // SAFETY: the object came from `addLocalMonitorForEventsMatchingMask:handler:`
        // and is removed exactly once.
        unsafe { NSEvent::removeMonitor(&self.0) };
    }
}

impl ChromeController {
    /// Starts watching the window's mouse and key events for human takeover.
    pub(crate) fn watch_human_input(&self) -> Option<InputMonitor> {
        let controller = Weak::from(self);
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit passes a valid event that outlives this call.
            let ev = unsafe { event.as_ref() };
            if let Some(controller) = controller.load() {
                controller.with_state(|s| {
                    s.modifiers_changed(ev);
                    s.page_event(ev);
                });
            }
            // Pass every event on unchanged.
            event.as_ptr()
        });
        let mask = NSEventMask::LeftMouseDown
            | NSEventMask::RightMouseDown
            | NSEventMask::OtherMouseDown
            | NSEventMask::KeyDown
            // Control coming up ends a Ctrl+Tab cycle. See `recent`.
            | NSEventMask::FlagsChanged;
        // SAFETY: the handler returns the event it was given, which is a valid pointer.
        let monitor =
            unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &handler) };
        if monitor.is_none() {
            tracing::warn!("cannot watch for human input. takeover only works from the pill");
        }
        monitor.map(InputMonitor)
    }
}

impl State {
    /// A real mouse or key event reached the app. If it landed in the shown page of an
    /// agent's tab, the human takes the tab over.
    fn page_event(&mut self, event: &NSEvent) {
        // A click in the pane without focus focuses it first, then counts there.
        self.split_click(event);
        let Some((tab, page)) = self.ui.mounted.clone() else {
            return;
        };
        if event.windowNumber() != self.ui.window.windowNumber() {
            return;
        }
        let input = match event.r#type() {
            NSEventType::KeyDown => {
                if !self.page_has_focus(&page) {
                    return;
                }
                PageInput::KeyDown {
                    command: event
                        .modifierFlags()
                        .contains(NSEventModifierFlags::Command),
                }
            }
            NSEventType::LeftMouseDown
            | NSEventType::RightMouseDown
            | NSEventType::OtherMouseDown => {
                if !self.page_under_pointer(event, &page) {
                    return;
                }
                PageInput::MouseDown
            }
            _ => return,
        };
        if let Some(control) = self.browser.human_input(tab, input) {
            self.content.control_changed(tab, &control);
            self.render(FADE_DURATION);
        }
    }

    /// True when the topmost view under the event is the page or inside it. The pill,
    /// the command bar and the sidebar peek sit above the page and do not count.
    pub(super) fn page_under_pointer(&self, event: &NSEvent, page: &NSView) -> bool {
        let Some(content) = self.ui.window.contentView() else {
            return false;
        };
        let at = event.locationInWindow();
        // `hitTest:` takes a point in the receiver's superview.
        // SAFETY: reading the view hierarchy on the main thread.
        let at = match unsafe { content.superview() } {
            Some(frame) => frame.convertPoint_fromView(at, None),
            None => at,
        };
        content
            .hitTest(at)
            .is_some_and(|hit| hit.isDescendantOf(page))
    }

    /// True when keyboard focus is in the page, not the address bar or command bar.
    fn page_has_focus(&self, page: &NSView) -> bool {
        self.ui
            .window
            .firstResponder()
            .and_then(|r| r.downcast::<NSView>().ok())
            .is_some_and(|view| view.isDescendantOf(page))
    }
}
