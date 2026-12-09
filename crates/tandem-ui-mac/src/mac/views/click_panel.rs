//! A panel that hands clicks on its buttons to its event view first.
//!
//! On a titled panel that is not key, AppKit's title bar code takes the first
//! click in the title bar's band for itself, so a button there needed two. This
//! panel looks at each click before the window handles it, and sends a click on
//! one of its buttons straight to its event view. A page in it gets the first
//! click too.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{
    DefinedClass as _, MainThreadMarker, MainThreadOnly, Message as _, define_class, msg_send,
};
use objc2_app_kit::{
    NSBackingStoreType, NSEvent, NSEventType, NSPanel, NSResponder, NSView, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{NSObject, NSRect};

use super::EventView;

/// Says whether a point, top-left origin, in a view `width` by `height` is on a
/// button: `(width, height, x, y)`.
pub(crate) type Claims = fn(f64, f64, f64, f64) -> bool;

/// Instance variables of [`ClickPanel`].
pub(crate) struct ClickPanelIvars {
    target: RefCell<Option<Retained<EventView>>>,
    claims: Cell<Option<Claims>>,
}

define_class!(
    // SAFETY: NSPanel may be subclassed. The override matches NSWindow's own
    // signature, and the ivars need no special drop handling.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemClickPanel"]
    #[ivars = ClickPanelIvars]
    pub(crate) struct ClickPanel;

    impl ClickPanel {
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            if event.r#type() == NSEventType::LeftMouseDown && self.claim(event) {
                return;
            }
            // SAFETY: passes the event on to NSWindow's own sendEvent:.
            let () = unsafe { msg_send![super(self), sendEvent: event] };
        }

        /// CEF asks a page's window whether the first click reaches the page, with 1
        /// for yes. A call floats over other apps, so one click on mute is enough.
        #[unsafe(method(acceptsFirstMouse))]
        fn accepts_first_mouse(&self) -> i32 {
            1
        }
    }

    unsafe impl NSObjectProtocol for ClickPanel {}
);

impl ClickPanel {
    /// Creates a panel with `style`, its content `frame` in screen points.
    pub(crate) fn create(
        mtm: MainThreadMarker,
        frame: NSRect,
        style: NSWindowStyleMask,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ClickPanelIvars {
            target: RefCell::new(None),
            claims: Cell::new(None),
        });
        // SAFETY: NSWindow's designated initializer, with valid arguments.
        unsafe {
            msg_send![
                super(this),
                initWithContentRect: frame,
                styleMask: style,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        }
    }

    /// Sends clicks that `claims` says are on a button to `target` first.
    pub(crate) fn send_clicks_to(&self, target: &EventView, claims: Claims) {
        *self.ivars().target.borrow_mut() = Some(target.retain());
        self.ivars().claims.set(Some(claims));
    }

    /// Hands `event` to the target if it lands on a button. True if it did.
    fn claim(&self, event: &NSEvent) -> bool {
        let Some(claims) = self.ivars().claims.get() else {
            return false;
        };
        let Some(target) = self.ivars().target.borrow().clone() else {
            return false;
        };
        let p = target.convertPoint_fromView(event.locationInWindow(), None);
        let size = target.bounds().size;
        if !claims(size.width, size.height, p.x, p.y) {
            return false;
        }
        // The button may close this panel. Keep it alive until the click returns.
        let _alive = self.retain();
        let view: &NSView = &target;
        view.mouseDown(event);
        true
    }
}
