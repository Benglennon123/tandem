//! The root view of a page that fills the browser window: the welcome and the
//! settings page. It sits on paper, lays out again when the window resizes, and
//! owns the page's drawn buttons and its keys.
//!
//! The buttons are drawn here rather than as native push buttons, so the one
//! that moves on is ink with `sheet` text, as the brand asks. Any view can be a
//! target: the stage hit tests it and reports its id. Every click inside the
//! stage is the page's: nothing reaches the sidebar or the page under it.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSEvent, NSScrollView, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::mac::style::{center_text, label, text_width};
use crate::mac::views::{Fill, Surface, hit_answer};
use crate::model::pointer::HitRule;
use crate::model::welcome::BUTTON_HEIGHT;
use crate::tokens::{Color, Face, TypeStyle, Weight, radius, space, text};

const KEY_RETURN: u16 = 36;
const KEY_ENTER: u16 = 76;
const KEY_ESCAPE: u16 = 53;
const KEY_DOWN: u16 = 125;
const KEY_UP: u16 = 126;

/// How a drawn button looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ButtonLook {
    /// Ink, with `sheet` words. The one that moves on.
    Filled,
    /// Quiet words in `ink-2`.
    Quiet,
}

/// A drawn button: its tile and its label.
pub(crate) struct ButtonViews {
    pub(crate) tile: Retained<Surface>,
    pub(crate) name: Retained<NSTextField>,
}

impl ButtonViews {
    fn new(mtm: MainThreadMarker, look: ButtonLook) -> Self {
        let (fill, tint) = match look {
            ButtonLook::Filled => (Fill::Status(Color::Ink), Color::Sheet),
            ButtonLook::Quiet => (Fill::Clear, Color::Ink2),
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
    pub(crate) fn width(&self) -> f64 {
        (text_width(&self.name) + 2.0 * space::S24).max(space::S48 * 2.0)
    }

    /// Places the button with its top left at `x`, `y`.
    pub(crate) fn place(&self, x: f64, y: f64, width: f64) {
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

/// A key the stage passes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StageKey {
    /// Return or Enter.
    Return,
    /// Escape, from the stage or from inside a text field.
    Escape,
    /// The up arrow.
    Up,
    /// The down arrow.
    Down,
}

/// What the stage tells its page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StageEvent {
    /// A target was clicked. Its id.
    Pressed(usize),
    /// A key was pressed while the stage had focus.
    Key(StageKey),
    /// The stage changed size.
    Resized,
}

/// Receives the stage's events.
type OnEvent = Box<dyn Fn(StageEvent)>;

/// Instance variables of [`Stage`].
#[derive(Default)]
pub(crate) struct StageIvars {
    on_event: RefCell<Option<OnEvent>>,
    targets: RefCell<Vec<(usize, Retained<NSView>)>>,
    pressed: Cell<Option<usize>>,
    /// Where wheel scrolls over a target go, so a list of targets still scrolls.
    scrollers: RefCell<Vec<Retained<NSScrollView>>>,
}

define_class!(
    // SAFETY: NSView may be subclassed. Overridden methods match NSView's
    // signatures, and the class is main thread only.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemPageStage"]
    #[ivars = StageIvars]
    pub(crate) struct Stage;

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
            let inside = contains(self.bounds(), local);
            let step = HitRule::TargetsFirst.step(inside, inside && self.target_at(local).is_some());
            // SAFETY: NSView's own hitTest: finds the section's controls.
            hit_answer(self, step, || unsafe { msg_send![super(self), hitTest: point] })
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().pressed.set(self.target_under(event));
            // Clicking off a text field takes the keys back.
            if let Some(window) = self.window() {
                window.makeFirstResponder(Some(self));
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let pressed = self.ivars().pressed.take();
            if let Some(id) = pressed.filter(|p| self.target_under(event) == Some(*p)) {
                self.emit(StageEvent::Pressed(id));
            }
        }

        // Clicks and scrolls that land on the stage stop here, so the chrome
        // under it never sees them.
        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, _event: &NSEvent) {}

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            let scrollers = self.ivars().scrollers.borrow();
            let under = scrollers.iter().find(|s| {
                let frame = s.convertRect_toView(s.bounds(), Some(self));
                !s.isHiddenOrHasHiddenAncestor() && contains(frame, point)
            });
            if let Some(scroller) = under {
                scroller.scrollWheel(event);
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let key = match event.keyCode() {
                KEY_RETURN | KEY_ENTER => StageKey::Return,
                KEY_ESCAPE => StageKey::Escape,
                KEY_UP => StageKey::Up,
                KEY_DOWN => StageKey::Down,
                // SAFETY: passes other keys on to NSView's own keyDown:.
                _ => return unsafe { msg_send![super(self), keyDown: event] },
            };
            self.emit(StageEvent::Key(key));
        }

        /// Escape from inside a section's text field.
        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            self.emit(StageEvent::Key(StageKey::Escape));
        }
    }

    unsafe impl NSObjectProtocol for Stage {}
);

impl Stage {
    /// An empty stage on `fill`: paper over the window, the page sheet in place
    /// of a page.
    pub(crate) fn new(mtm: MainThreadMarker, fill: Fill) -> Retained<Self> {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(800.0, 600.0));
        let this = Self::alloc(mtm).set_ivars(StageIvars::default());
        // SAFETY: initWithFrame: is NSView's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.setWantsLayer(true);
        let paper = Surface::new(mtm, fill, 0.0);
        paper.setFrame(this.bounds());
        paper.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        this.addSubview(&paper);
        this
    }

    /// Sets what runs on each click, key and resize.
    pub(crate) fn on_event(&self, f: impl Fn(StageEvent) + 'static) {
        *self.ivars().on_event.borrow_mut() = Some(Box::new(f));
    }

    /// Makes a button, adds it to `parent` and lets the stage hit test it as `id`.
    pub(crate) fn button(
        &self,
        mtm: MainThreadMarker,
        id: usize,
        look: ButtonLook,
        parent: &NSView,
    ) -> ButtonViews {
        let views = ButtonViews::new(mtm, look);
        parent.addSubview(&views.tile);
        self.target(id, &views.tile);
        views
    }

    /// Reports clicks on `view`, already in the stage, as `id`.
    pub(crate) fn target(&self, id: usize, view: &NSView) {
        self.ivars()
            .targets
            .borrow_mut()
            .push((id, objc2::Message::retain(view)));
    }

    /// Sends wheel scrolls that land on the stage over `view`, such as over one of
    /// its targets, to `view`.
    pub(crate) fn scroll_with(&self, view: &NSScrollView) {
        self.ivars()
            .scrollers
            .borrow_mut()
            .push(objc2::Message::retain(view));
    }

    /// Stops reporting clicks on every target whose id is `from` or more.
    pub(crate) fn drop_targets(&self, from: usize) {
        self.ivars()
            .targets
            .borrow_mut()
            .retain(|(id, _)| *id < from);
    }

    fn emit(&self, event: StageEvent) {
        if let Some(f) = self.ivars().on_event.borrow().as_ref() {
            f(event);
        }
    }

    fn target_under(&self, event: &NSEvent) -> Option<usize> {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        self.target_at(point)
    }

    fn target_at(&self, point: NSPoint) -> Option<usize> {
        self.ivars().targets.borrow().iter().find_map(|(id, view)| {
            // Only the part not clipped away, so a row scrolled out of sight takes no click.
            let frame = view.convertRect_toView(view.visibleRect(), Some(self));
            let seen = frame.size.width > 0.0 && frame.size.height > 0.0;
            (seen && !view.isHiddenOrHasHiddenAncestor() && contains(frame, point)).then_some(*id)
        })
    }
}

fn contains(rect: NSRect, p: NSPoint) -> bool {
    p.x >= rect.origin.x
        && p.y >= rect.origin.y
        && p.x <= rect.origin.x + rect.size.width
        && p.y <= rect.origin.y + rect.size.height
}
