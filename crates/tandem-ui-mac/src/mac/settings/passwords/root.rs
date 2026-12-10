//! The page's root view. It says when the page leaves the screen, whichever way that
//! happens: another pane, Done, another tab or a closed window.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSControlTextEditingDelegate, NSTextFieldDelegate, NSView};
use objc2_foundation::{NSNotification, NSPoint, NSRect, NSSize};

use super::super::BODY_WIDTH;

/// What the root view tells the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RootEvent {
    /// The page left the screen.
    Left,
    /// The text in the search field changed.
    Typed,
}

/// Receives the view's events.
type OnEvent = Box<dyn Fn(RootEvent)>;

/// Instance variables of [`Root`].
#[derive(Default)]
pub(super) struct RootIvars {
    on_event: RefCell<Option<OnEvent>>,
}

define_class!(
    // SAFETY: NSView may be subclassed. Overridden methods match NSView's signatures,
    // and the class is main thread only.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemPasswordsRoot"]
    #[ivars = RootIvars]
    pub(super) struct Root;

    impl Root {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(viewDidHide))]
        fn did_hide(&self) {
            // SAFETY: NSView's own viewDidHide, which takes nothing.
            let () = unsafe { msg_send![super(self), viewDidHide] };
            self.emit(RootEvent::Left);
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn did_move_to_window(&self) {
            // SAFETY: NSView's own viewDidMoveToWindow, which takes nothing.
            let () = unsafe { msg_send![super(self), viewDidMoveToWindow] };
            if self.window().is_none() {
                self.emit(RootEvent::Left);
            }
        }
    }

    unsafe impl NSObjectProtocol for Root {}

    unsafe impl NSControlTextEditingDelegate for Root {
        #[unsafe(method(controlTextDidChange:))]
        fn text_did_change(&self, _notification: &NSNotification) {
            self.emit(RootEvent::Typed);
        }
    }

    unsafe impl NSTextFieldDelegate for Root {}
);

impl Root {
    pub(super) fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(BODY_WIDTH, 0.0));
        let this = Self::alloc(mtm).set_ivars(RootIvars::default());
        // SAFETY: initWithFrame: is NSView's designated initializer.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    /// Sets who gets the events.
    pub(super) fn on_event(&self, f: impl Fn(RootEvent) + 'static) {
        *self.ivars().on_event.borrow_mut() = Some(Box::new(f));
    }

    fn emit(&self, event: RootEvent) {
        if let Some(f) = self.ivars().on_event.borrow().as_ref() {
            f(event);
        }
    }
}
