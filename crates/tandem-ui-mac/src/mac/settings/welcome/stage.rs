//! The welcome's root view: it fills the browser window, lays out again when the
//! window resizes, and owns the welcome's three buttons and its keys.
//!
//! The buttons are drawn here rather than as native push buttons, so the one
//! that moves on is ink with `sheet` text, as the brand asks. Return moves on and
//! Escape skips. Every click inside the stage is the welcome's: nothing reaches
//! the sidebar or the page under it.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSEvent, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::mac::style::{center_text, label, text_width};
use crate::mac::views::{Fill, Surface};
use crate::model::welcome::BUTTON_HEIGHT;
use crate::tokens::{Color, Face, TypeStyle, Weight, radius, space, text};

const KEY_RETURN: u16 = 36;
const KEY_ENTER: u16 = 76;
const KEY_ESCAPE: u16 = 53;

/// One of the welcome's buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StageButton {
    /// Moves on, or finishes on the last step. Ink.
    Next,
    /// Goes back a step. Quiet.
    Back,
    /// Leaves the welcome. Quiet.
    Skip,
}

/// A drawn button: its tile and its label.
pub(super) struct ButtonViews {
    pub(super) tile: Retained<Surface>,
    pub(super) name: Retained<NSTextField>,
}

impl ButtonViews {
    fn new(mtm: MainThreadMarker, button: StageButton) -> Self {
        let (fill, tint) = match button {
            StageButton::Next => (Fill::Status(Color::Ink), Color::Sheet),
            StageButton::Back | StageButton::Skip => (Fill::Clear, Color::Ink2),
        };
        let style = TypeStyle {
            weight: Weight::Medium,
            ..text::TITLE
        };
        let tile = Surface::new(mtm, fill, radius::CONTROL);
        let name = label(mtm, "", style, Face::Ui, tint);
        center_text(&name);
        tile.addSubview(&name);
        Self { tile, name }
    }

    /// The width the button needs for its title.
    pub(super) fn width(&self) -> f64 {
        (text_width(&self.name) + 2.0 * space::S24).max(space::S48 * 2.0)
    }

    /// Places the button with its top left at `x`, `y`.
    pub(super) fn place(&self, x: f64, y: f64, width: f64) {
        self.tile.setFrame(NSRect::new(
            NSPoint::new(x, y),
            NSSize::new(width, BUTTON_HEIGHT),
        ));
        let line = self.name.intrinsicContentSize().height.ceil();
        self.name.setFrame(NSRect::new(
            NSPoint::new(0.0, ((BUTTON_HEIGHT - line) / 2.0).round()),
            NSSize::new(width, line),
        ));
    }
}

/// What the stage tells the welcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StageEvent {
    /// A button was clicked, or its key pressed.
    Pressed(StageButton),
    /// The stage changed size.
    Resized,
}

/// Receives the stage's events.
type OnEvent = Box<dyn Fn(StageEvent)>;

/// Instance variables of [`Stage`].
#[derive(Default)]
pub(super) struct StageIvars {
    on_event: RefCell<Option<OnEvent>>,
    buttons: RefCell<Vec<(StageButton, Retained<Surface>)>>,
    pressed: Cell<Option<StageButton>>,
}

define_class!(
    // SAFETY: NSView may be subclassed. Overridden methods match NSView's
    // signatures, and the class is main thread only.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemWelcomeStage"]
    #[ivars = StageIvars]
    pub(super) struct Stage;

    impl Stage {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: NSView's own setFrameSize: with the same argument.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            self.emit(StageEvent::Resized);
        }

        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            // SAFETY: reads this view's own superview on the main thread.
            let parent = unsafe { self.superview() };
            let local = self.convertPoint_fromView(point, parent.as_deref());
            if !contains(self.bounds(), local) {
                return std::ptr::null_mut();
            }
            if self.button_at(local).is_some() {
                let me: &NSView = self;
                return std::ptr::from_ref(me).cast_mut();
            }
            // SAFETY: NSView's own hitTest: finds the section's controls.
            unsafe { msg_send![super(self), hitTest: point] }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().pressed.set(self.button_under(event));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let pressed = self.ivars().pressed.take();
            if let Some(button) = pressed.filter(|p| self.button_under(event) == Some(*p)) {
                self.emit(StageEvent::Pressed(button));
            }
        }

        // Clicks and scrolls that land on the stage stop here, so the chrome
        // under it never sees them.
        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, _event: &NSEvent) {}

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, _event: &NSEvent) {}

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            match event.keyCode() {
                KEY_RETURN | KEY_ENTER => self.emit(StageEvent::Pressed(StageButton::Next)),
                KEY_ESCAPE => self.emit(StageEvent::Pressed(StageButton::Skip)),
                // SAFETY: passes other keys on to NSView's own keyDown:.
                _ => unsafe { msg_send![super(self), keyDown: event] },
            }
        }

        /// Escape from inside a section's text field.
        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            self.emit(StageEvent::Pressed(StageButton::Skip));
        }
    }

    unsafe impl NSObjectProtocol for Stage {}
);

impl Stage {
    /// An empty stage on paper.
    pub(super) fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(800.0, 600.0));
        let this = Self::alloc(mtm).set_ivars(StageIvars::default());
        // SAFETY: initWithFrame: is NSView's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.setWantsLayer(true);
        let paper = Surface::new(mtm, Fill::Paper, 0.0);
        paper.setFrame(this.bounds());
        paper.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        this.addSubview(&paper);
        this
    }

    /// Sets what runs on each click, key and resize.
    pub(super) fn on_event(&self, f: impl Fn(StageEvent) + 'static) {
        *self.ivars().on_event.borrow_mut() = Some(Box::new(f));
    }

    /// Makes a button, adds it to `parent` and lets the stage hit test it.
    pub(super) fn button(
        &self,
        mtm: MainThreadMarker,
        button: StageButton,
        parent: &NSView,
    ) -> ButtonViews {
        let views = ButtonViews::new(mtm, button);
        parent.addSubview(&views.tile);
        self.ivars()
            .buttons
            .borrow_mut()
            .push((button, views.tile.clone()));
        views
    }

    fn emit(&self, event: StageEvent) {
        if let Some(f) = self.ivars().on_event.borrow().as_ref() {
            f(event);
        }
    }

    fn button_under(&self, event: &NSEvent) -> Option<StageButton> {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        self.button_at(point)
    }

    fn button_at(&self, point: NSPoint) -> Option<StageButton> {
        self.ivars()
            .buttons
            .borrow()
            .iter()
            .find_map(|(button, tile)| {
                let frame = tile.convertRect_toView(tile.bounds(), Some(self));
                (!tile.isHiddenOrHasHiddenAncestor() && contains(frame, point)).then_some(*button)
            })
    }
}

fn contains(rect: NSRect, p: NSPoint) -> bool {
    p.x >= rect.origin.x
        && p.y >= rect.origin.y
        && p.x <= rect.origin.x + rect.size.width
        && p.y <= rect.origin.y + rect.size.height
}
