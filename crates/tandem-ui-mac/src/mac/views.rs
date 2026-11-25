//! The two custom view classes the chrome is built from.
//!
//! - [`EventView`] forwards pointer, scroll and resize events to a Rust closure.
//!   It draws nothing.
//! - [`Surface`] is a layer-backed view whose background, corner radius and
//!   shadow follow a [`Fill`]. It resolves colours in `updateLayer`, so light
//!   and dark mode switch without redrawing anything else.
//!
//! Both are flipped, so frames use the model's top-left origin.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{
    AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSColor, NSEvent, NSEventPhase, NSResponder, NSTrackingArea, NSTrackingAreaOptions, NSView,
};
use objc2_core_foundation::CGSize;
use objc2_core_graphics::CGPath;
use objc2_foundation::{NSArray, NSObject, NSPoint, NSRect, NSSize};
use objc2_quartz_core::kCACornerCurveContinuous;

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
}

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
}

/// Receives events. Returns true if it handled the event.
pub(crate) type Handler = Box<dyn Fn(Source, ViewEvent) -> bool>;

/// Instance variables of [`EventView`].
pub(crate) struct EventViewIvars {
    source: Source,
    capture: bool,
    report_resize: bool,
    handler: RefCell<Option<Handler>>,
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

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            // SAFETY: calls NSView's own hitTest: with the same argument.
            let hit: *mut NSView = unsafe { msg_send![super(self), hitTest: point] };
            if self.ivars().capture && !hit.is_null() {
                // Swallow hits on labels and rows so this view sees every click.
                let me: &NSView = self;
                std::ptr::from_ref(me).cast_mut()
            } else {
                hit
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if !self.pointer(event, Pointer::Down)
                && let Some(window) = self.window()
            {
                window.performWindowDragWithEvent(event);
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
            let handled = self.emit(ViewEvent::Scroll {
                dx: event.scrollingDeltaX(),
                dy: event.scrollingDeltaY(),
                phase,
            });
            if !handled {
                // SAFETY: passes the event on to NSView's own scrollWheel:.
                let () = unsafe { msg_send![super(self), scrollWheel: event] };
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
        let options = NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveInActiveApp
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
        })
    }
}

/// What a [`Surface`] paints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fill {
    /// Nothing. Still clips and casts a shadow if asked.
    Clear,
    /// A tab row.
    Row {
        /// The row's tab is active.
        selected: bool,
        /// The pointer is over it.
        hovered: bool,
    },
    /// The square behind a stand-in favicon.
    Badge,
    /// A space dot.
    Dot {
        /// The dot's space is showing.
        active: bool,
    },
    /// Page background.
    Page,
    /// A hairline.
    Separator,
    /// A command bar result.
    Result {
        /// The result is highlighted.
        selected: bool,
    },
    /// A small icon button: toolbar buttons and tab close buttons.
    Tool {
        /// The pointer is over it.
        hovered: bool,
    },
    /// The address bar.
    Address {
        /// The pointer is over it.
        hovered: bool,
    },
    /// The inverted badge of a tab an agent owns.
    AgentBadge,
    /// The control pill: solid ink.
    Pill,
    /// Paper colour, for marks drawn on the pill.
    Inverse,
    /// One circle of the brand mark.
    Mark {
        /// Filled, or drawn as a ring.
        solid: bool,
    },
}

impl Fill {
    /// True for a selected row or tile, which lifts off the sidebar in light mode.
    fn lifted(self) -> bool {
        matches!(self, Self::Row { selected: true, .. })
    }
}

/// Instance variables of [`Surface`].
pub(crate) struct SurfaceIvars {
    fill: Cell<Fill>,
    radius: Cell<f64>,
    shadow: Cell<bool>,
    outline: Cell<f64>,
}

define_class!(
    // SAFETY: NSView may be subclassed. Every override below matches AppKit's
    // signature, and the ivars are plain `Cell`s.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemSurface"]
    #[ivars = SurfaceIvars]
    pub(crate) struct Surface;

    impl Surface {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            true
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            self.apply();
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: NSView's own setFrameSize: does the resize.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            if self.ivars().shadow.get() || self.ivars().fill.get().lifted() {
                self.update_shadow_path();
            }
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            self.setNeedsDisplay(true);
        }
    }

    unsafe impl NSObjectProtocol for Surface {}
);

impl Surface {
    /// Creates a layer-backed surface.
    pub(crate) fn new(mtm: MainThreadMarker, fill: Fill, radius: f64) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(SurfaceIvars {
            fill: Cell::new(fill),
            radius: Cell::new(radius),
            shadow: Cell::new(false),
            outline: Cell::new(0.0),
        });
        // SAFETY: initWithFrame: is NSView's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        this.setWantsLayer(true);
        if let Some(layer) = this.layer() {
            // SAFETY: reading an immutable framework constant.
            layer.setCornerCurve(unsafe { kCACornerCurveContinuous });
        }
        this.setNeedsDisplay(true);
        this
    }

    /// Changes what the surface paints. Cheap when nothing changed.
    pub(crate) fn set_fill(&self, fill: Fill) {
        if self.ivars().fill.replace(fill) != fill {
            self.setNeedsDisplay(true);
        }
    }

    /// Sets the corner radius. Animates when called inside an animation group.
    pub(crate) fn set_radius(&self, radius: f64) {
        self.ivars().radius.set(radius);
        if let Some(layer) = self.layer() {
            layer.setCornerRadius(radius);
        }
        if self.ivars().shadow.get() {
            self.update_shadow_path();
        }
    }

    /// Draws an ink outline of `width` points. Zero removes it.
    pub(crate) fn set_outline(&self, width: f64) {
        if self.ivars().outline.replace(width).to_bits() != width.to_bits() {
            self.setNeedsDisplay(true);
        }
    }

    /// Clips subviews to the rounded bounds.
    pub(crate) fn set_clips(&self, clips: bool) {
        if let Some(layer) = self.layer() {
            layer.setMasksToBounds(clips);
        }
    }

    /// Turns the soft drop shadow on or off. Animates inside an animation group.
    pub(crate) fn set_shadow(&self, on: bool) {
        self.ivars().shadow.set(on);
        let dark = is_dark(&self.effectiveAppearance());
        if let Some(layer) = self.layer() {
            let opacity = match (on, dark) {
                (false, _) => 0.0,
                (true, false) => 0.14,
                (true, true) => 0.45,
            };
            layer.setShadowOpacity(opacity);
        }
        if on {
            self.update_shadow_path();
        }
    }

    fn update_shadow_path(&self) {
        let Some(layer) = self.layer() else { return };
        let radius = self.ivars().radius.get();
        // SAFETY: a null transform is allowed and means identity.
        let path =
            unsafe { CGPath::with_rounded_rect(self.bounds(), radius, radius, std::ptr::null()) };
        layer.setShadowPath(Some(&path));
    }

    fn apply(&self) {
        let Some(layer) = self.layer() else { return };
        let dark = is_dark(&self.effectiveAppearance());
        let fill = self.ivars().fill.get();
        let color = fill_color(fill, dark);
        layer.setBackgroundColor(color.map(|c| c.CGColor()).as_deref());
        layer.setCornerRadius(self.ivars().radius.get());
        let outline = self.ivars().outline.get();
        if let Fill::Mark { solid: false } = fill {
            layer.setBorderWidth(1.5);
            layer.setBorderColor(Some(&NSColor::labelColor().CGColor()));
        } else if outline > 0.0 {
            // Hairlines on rows stay quiet. The page outline is the strong signal.
            let alpha = match (outline >= 2.0, dark) {
                (true, false) => 0.7,
                (true, true) => 0.55,
                (false, false) => 0.28,
                (false, true) => 0.3,
            };
            let ink = NSColor::labelColor().colorWithAlphaComponent(alpha);
            layer.setBorderWidth(outline);
            layer.setBorderColor(Some(&ink.CGColor()));
        } else {
            layer.setBorderWidth(0.0);
        }
        if self.ivars().shadow.get() {
            layer.setShadowColor(Some(&NSColor::blackColor().CGColor()));
            layer.setShadowRadius(if dark { 16.0 } else { 14.0 });
            layer.setShadowOffset(CGSize::new(0.0, -2.0));
            layer.setShadowOpacity(if dark { 0.45 } else { 0.14 });
            self.update_shadow_path();
        } else if fill.lifted() && !dark {
            // A hairline lift under the selected tab, like a sheet of paper.
            layer.setShadowColor(Some(&NSColor::blackColor().CGColor()));
            layer.setShadowRadius(2.0);
            layer.setShadowOffset(CGSize::new(0.0, -0.5));
            layer.setShadowOpacity(0.12);
            self.update_shadow_path();
        } else {
            layer.setShadowOpacity(0.0);
        }
    }
}

fn white(white: f64, alpha: f64) -> Option<Retained<NSColor>> {
    Some(NSColor::colorWithWhite_alpha(white, alpha))
}

/// The colour for a fill in light or dark mode. A calm, grey palette on top of system colours.
fn fill_color(fill: Fill, dark: bool) -> Option<Retained<NSColor>> {
    match (fill, dark) {
        (Fill::Clear, _) => None,
        (Fill::Row { selected: true, .. }, false) => white(1.0, 0.78),
        (Fill::Row { selected: true, .. }, true) => white(1.0, 0.12),
        (Fill::Row { hovered: true, .. }, false) => white(0.0, 0.05),
        (Fill::Row { hovered: true, .. }, true) => white(1.0, 0.06),
        (Fill::Row { .. }, _) => None,
        (Fill::Badge, false) => white(0.0, 0.08),
        (Fill::Badge, true) => white(1.0, 0.14),
        (Fill::Dot { active: true }, _) => Some(NSColor::labelColor()),
        (Fill::Dot { active: false }, _) => Some(NSColor::quaternaryLabelColor()),
        (Fill::Page, _) => Some(NSColor::textBackgroundColor()),
        (Fill::Separator, _) => Some(NSColor::separatorColor()),
        (Fill::Result { selected: true }, false) => white(0.0, 0.07),
        (Fill::Result { selected: true }, true) => white(1.0, 0.09),
        (Fill::Result { selected: false }, _) => None,
        (Fill::Tool { hovered: true }, false) => white(0.0, 0.07),
        (Fill::Tool { hovered: true }, true) => white(1.0, 0.10),
        (Fill::Tool { hovered: false }, _) => None,
        (Fill::Address { hovered: false }, false) => white(0.0, 0.045),
        (Fill::Address { hovered: true }, false) => white(0.0, 0.075),
        (Fill::Address { hovered: false }, true) => white(1.0, 0.065),
        (Fill::Address { hovered: true }, true) => white(1.0, 0.095),
        (Fill::Mark { solid: true } | Fill::AgentBadge | Fill::Pill, _) => {
            Some(NSColor::labelColor())
        }
        (Fill::Inverse, _) => Some(NSColor::textBackgroundColor()),
        (Fill::Mark { solid: false }, _) => None,
    }
}

/// True when an appearance is a dark one.
pub(crate) fn is_dark(appearance: &NSAppearance) -> bool {
    // SAFETY: reading immutable framework constants.
    let (aqua, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let names = NSArray::from_slice(&[aqua, dark]);
    appearance
        .bestMatchFromAppearancesWithNames(&names)
        .is_some_and(|name| name.isEqualToString(dark))
}
