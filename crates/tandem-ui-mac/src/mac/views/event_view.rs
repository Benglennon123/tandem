//! [`EventView`]: forwards pointer, scroll and resize events to a Rust closure.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{
    AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
};
use objc2_app_kit::{
    NSEvent, NSEventModifierFlags, NSEventPhase, NSResponder, NSTrackingArea,
    NSTrackingAreaOptions, NSView, NSWindow,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSUserDefaults, ns_string};

use super::hit_answer;
use crate::model::pointer::HitRule;

/// Which chrome part an [`EventView`] belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// The window's content view.
    Root,
    /// The sidebar.
    Sidebar,
    /// The command bar's result list.
    Results,
    /// The transparent layer behind the command bar that dismisses it.
    Scrim,
    /// The control pill over an agent's page.
    Pill,
    /// The trail card under the control pill.
    Trail,
    /// The replay card over the page.
    Replay,
    /// The card beside a tab row the pointer rests on.
    TabCard,
    /// The Downloads card, above the downloads button or under it.
    Downloads,
    /// The Closed panel over the sidebar's tab list.
    Closed,
    /// The Closed row at the bottom of the sidebar's tab list.
    ClosedRow,
    /// The scrim behind a Glance, which dismisses it.
    Glance,
    /// The floating picture in picture window, over its video.
    Pip,
    /// A web panel's header.
    Panel,
    /// The strip on a web panel's inner edge that drags its width.
    PanelGrip,
    /// The bar of web panel icons.
    PanelBar,
    /// A tab's last frame, over its page while the page loads again.
    LastFrame,
}

/// Kind of pointer event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pointer {
    /// Button pressed.
    Down,
    /// Moved with the button held.
    Dragged,
    /// Button released.
    Up,
    /// Moved with no button held.
    Moved,
    /// Left the view.
    Exited,
    /// Right button pressed, or the left with Control held: asks for a context menu.
    Secondary,
    /// Middle button released over the view.
    Middle,
}

/// Points a mouse wheel moves per line, NSScrollView's default line scroll.
const WHEEL_LINE: f64 = 10.0;

/// Phase of a trackpad scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScrollPhase {
    /// Fingers touched down.
    Began,
    /// Fingers moved.
    Changed,
    /// Fingers lifted.
    Ended,
    /// The system cancelled the gesture.
    Cancelled,
    /// Momentum, mouse wheels and anything else.
    Other,
}

/// An event from an [`EventView`], in that view's flipped coordinates.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ViewEvent {
    /// A pointer event.
    Pointer {
        /// What happened.
        kind: Pointer,
        /// Horizontal position.
        x: f64,
        /// Vertical position, from the top.
        y: f64,
        /// The click count for a button press, so double-click actions can use
        /// the system's own timing and distance thresholds.
        clicks: isize,
    },
    /// A scroll or two-finger swipe.
    Scroll {
        /// Horizontal delta. Positive when content should move right.
        dx: f64,
        /// Vertical delta.
        dy: f64,
        /// Gesture phase.
        phase: ScrollPhase,
    },
    /// The view changed size.
    Resized,
    /// The view switched between light and dark.
    Appearance,
}

/// Receives events. Returns true if it handled the event.
pub(crate) type Handler = Box<dyn Fn(Source, ViewEvent) -> bool>;

/// Instance variables of [`EventView`].
pub(crate) struct EventViewIvars {
    source: Source,
    capture: bool,
    report_resize: bool,
    handler: RefCell<Option<Handler>>,
    /// The view holds the keys, as the sidebar does after F6.
    takes_keys: Cell<bool>,
}

define_class!(
    // SAFETY: NSView may be subclassed. Every override below matches AppKit's
    // signature, and the ivars need no special drop handling.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemEventView"]
    #[ivars = EventViewIvars]
    pub(crate) struct EventView;

    impl EventView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // Only while it holds the keys, so a click never takes them from the page.
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            self.ivars().takes_keys.get()
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            // Capturing views swallow hits on labels and rows so they see every click.
            let rule = if self.ivars().capture {
                HitRule::Capture
            } else {
                HitRule::Plain
            };
            // SAFETY: calls NSView's own hitTest: with the same argument.
            hit_answer(self, rule.step(true, false), || unsafe {
                msg_send![super(self), hitTest: point]
            })
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            // Control click is the Mac's right click.
            if event.modifierFlags().contains(NSEventModifierFlags::Control)
                && self.pointer(event, Pointer::Secondary)
            {
                return;
            }
            if !self.pointer(event, Pointer::Down)
                && let Some(window) = self.window()
            {
                let chrome = matches!(self.ivars().source, Source::Root | Source::Sidebar);
                if chrome && event.clickCount() == 2 {
                    title_bar_double_click(&window);
                } else {
                    window.performWindowDragWithEvent(event);
                }
            }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            if !self.pointer(event, Pointer::Secondary) {
                // SAFETY: passes the event on to NSView's own rightMouseDown:.
                let () = unsafe { msg_send![super(self), rightMouseDown: event] };
            }
        }

        #[unsafe(method(otherMouseUp:))]
        fn other_mouse_up(&self, event: &NSEvent) {
            // Button 2 is the middle button. Others, such as back and forward, pass on.
            if event.buttonNumber() != 2 || !self.pointer(event, Pointer::Middle) {
                // SAFETY: passes the event on to NSView's own otherMouseUp:.
                let () = unsafe { msg_send![super(self), otherMouseUp: event] };
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.pointer(event, Pointer::Dragged);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            self.pointer(event, Pointer::Up);
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.pointer(event, Pointer::Moved);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, event: &NSEvent) {
            self.pointer(event, Pointer::Exited);
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let phase = event.phase();
            let phase = if !event.momentumPhase().is_empty() || !event.hasPreciseScrollingDeltas() {
                ScrollPhase::Other
            } else if phase.contains(NSEventPhase::Began) {
                ScrollPhase::Began
            } else if phase.contains(NSEventPhase::Changed) {
                ScrollPhase::Changed
            } else if phase.contains(NSEventPhase::Ended) {
                ScrollPhase::Ended
            } else if phase.contains(NSEventPhase::Cancelled) {
                ScrollPhase::Cancelled
            } else {
                ScrollPhase::Other
            };
            // A mouse wheel counts in lines. Make them points, as NSScrollView does.
            let unit = if event.hasPreciseScrollingDeltas() {
                1.0
            } else {
                WHEEL_LINE
            };
            let handled = self.emit(ViewEvent::Scroll {
                dx: event.scrollingDeltaX() * unit,
                dy: event.scrollingDeltaY() * unit,
                phase,
            });
            if !handled {
                // SAFETY: passes the event on to NSView's own scrollWheel:.
                let () = unsafe { msg_send![super(self), scrollWheel: event] };
            }
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            // Only once the view is in a window: before then nothing is drawn.
            if self.window().is_some() {
                self.emit(ViewEvent::Appearance);
            }
        }

        #[unsafe(method(resizeSubviewsWithOldSize:))]
        fn resize_subviews(&self, old: NSSize) {
            // SAFETY: lets NSView apply autoresizing masks first.
            let () = unsafe { msg_send![super(self), resizeSubviewsWithOldSize: old] };
            if self.ivars().report_resize {
                self.emit(ViewEvent::Resized);
            }
        }
    }

    unsafe impl NSObjectProtocol for EventView {}
);

/// What a double click on a title bar does, as set in System Settings. The
/// sidebar and the tab strip stand in for tandem's title bar.
fn title_bar_double_click(window: &NSWindow) {
    let action = NSUserDefaults::standardUserDefaults()
        .stringForKey(ns_string!("AppleActionOnDoubleClick"))
        .map(|s| s.to_string());
    match action.as_deref() {
        Some("None") => {}
        Some("Minimize") => window.performMiniaturize(None),
        _ => window.performZoom(None),
    }
}

impl EventView {
    /// Creates a layer-backed event view.
    ///
    /// `capture` makes it the target of every click inside it, even over subviews.
    /// `report_resize` sends [`ViewEvent::Resized`] when its size changes.
    pub(crate) fn new(
        mtm: MainThreadMarker,
        source: Source,
        capture: bool,
        report_resize: bool,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(EventViewIvars {
            source,
            capture,
            report_resize,
            handler: RefCell::new(None),
            takes_keys: Cell::new(false),
        });
        // SAFETY: initWithFrame: is NSView's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        this.setWantsLayer(true);
        this
    }

    /// Sets the closure that receives this view's events.
    pub(crate) fn set_handler(&self, handler: Handler) {
        *self.ivars().handler.borrow_mut() = Some(handler);
    }

    /// Starts reporting pointer moves and exits while the app is active.
    pub(crate) fn track_pointer(&self) {
        self.track_with(NSTrackingAreaOptions::ActiveInActiveApp);
    }

    /// Starts reporting pointer moves and exits even while another app is active,
    /// for a window that floats over other apps.
    pub(crate) fn track_pointer_always(&self) {
        self.track_with(NSTrackingAreaOptions::ActiveAlways);
    }

    fn track_with(&self, when: NSTrackingAreaOptions) {
        let options = NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::MouseEnteredAndExited
            | when
            | NSTrackingAreaOptions::InVisibleRect;
        let owner: &AnyObject = self;
        // SAFETY: the owner is this view, which outlives its own tracking areas.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                options,
                Some(owner),
                None,
            )
        };
        self.addTrackingArea(&area);
    }

    /// Lets the view hold the keys, or not. The caller makes it first responder.
    pub(crate) fn set_takes_keys(&self, on: bool) {
        self.ivars().takes_keys.set(on);
    }

    /// Hands `event` to the view's closure as if AppKit sent it. VoiceOver's
    /// press arrives this way, so it runs the same code as a click.
    pub(crate) fn send(&self, event: ViewEvent) -> bool {
        self.emit(event)
    }

    fn emit(&self, event: ViewEvent) -> bool {
        let handler = self.ivars().handler.borrow();
        handler
            .as_ref()
            .is_some_and(|h| h(self.ivars().source, event))
    }

    fn pointer(&self, event: &NSEvent, kind: Pointer) -> bool {
        let p = self.convertPoint_fromView(event.locationInWindow(), None);
        self.emit(ViewEvent::Pointer {
            kind,
            x: p.x,
            y: p.y,
            // AppKit rejects clickCount on tracking events such as mouseExited.
            clicks: if matches!(kind, Pointer::Down) {
                event.clickCount()
            } else {
                0
            },
        })
    }
}
