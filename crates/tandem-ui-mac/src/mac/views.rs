//! The two custom view classes the chrome is built from.
//!
//! - [`EventView`] forwards pointer, scroll and resize events to a Rust closure.
//!   It draws nothing.
//! - [`Surface`] is a layer-backed view whose background, corner radius and
//!   shadow follow a [`Fill`] of brand tokens. It resolves colors in `updateLayer`, so light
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
    NSAppearanceCustomization, NSEvent, NSEventPhase, NSResponder, NSTrackingArea,
    NSTrackingAreaOptions, NSView,
};
use objc2_core_foundation::CGSize;
use objc2_core_graphics::CGPath;
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize};
use objc2_quartz_core::kCACornerCurveContinuous;

use super::style::{is_dark, resolved, srgb};
use crate::tokens::{Color, HAIRLINE, shadow};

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

/// What a [`Surface`] paints. Every fill is a brand token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fill {
    /// Nothing. Still clips and casts a shadow if asked.
    Clear,
    /// The window and sidebar background.
    Paper,
    /// A raised surface: the command bar and the control pill.
    Sheet,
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
    /// The page sheet behind web content.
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
    /// A status dot in a token color: the agent accent or needs-you.
    Status(Color),
    /// One circle of the brand mark, always in ink.
    Mark {
        /// Filled, or drawn as a ring.
        solid: bool,
    },
}

/// Opacity of `wash` on a row the pointer is over but that is not selected,
/// so hover reads lighter than selection.
const HOVER_WASH: f64 = 0.6;

/// Width of the ring in the brand mark.
const MARK_RING: f64 = 1.5;

impl Fill {
    /// The token and opacity this fill paints, or `None` for nothing.
    fn token(self) -> Option<(Color, f64)> {
        match self {
            Self::Clear
            | Self::Mark { solid: false }
            | Self::Row {
                selected: false,
                hovered: false,
            }
            | Self::Result { selected: false }
            | Self::Tool { hovered: false } => None,
            Self::Paper => Some((Color::Paper, 1.0)),
            Self::Sheet | Self::Page | Self::Address { hovered: false } => {
                Some((Color::Sheet, 1.0))
            }
            Self::Row { selected: true, .. }
            | Self::Result { selected: true }
            | Self::Tool { hovered: true }
            | Self::Address { hovered: true } => Some((Color::Wash, 1.0)),
            Self::Row { hovered: true, .. } => Some((Color::Wash, HOVER_WASH)),
            Self::Badge | Self::Separator => Some((Color::Rule, 1.0)),
            Self::Dot { active: true } | Self::AgentBadge | Self::Mark { solid: true } => {
                Some((Color::Ink, 1.0))
            }
            Self::Dot { active: false } => Some((Color::Ink3, 1.0)),
            Self::Status(color) => Some((color, 1.0)),
        }
    }
}

/// A border drawn around a [`Surface`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Outline {
    /// The token it is drawn in.
    pub(crate) color: Color,
    /// Width in points.
    pub(crate) width: f64,
}

/// Instance variables of [`Surface`].
pub(crate) struct SurfaceIvars {
    fill: Cell<Fill>,
    radius: Cell<f64>,
    shadow: Cell<bool>,
    outline: Cell<Option<Outline>>,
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
            if self.ivars().shadow.get() {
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
            outline: Cell::new(None),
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

    /// Draws an outline in a token color. `None` removes it.
    pub(crate) fn set_outline(&self, outline: Option<Outline>) {
        if self.ivars().outline.replace(outline) != outline {
            self.setNeedsDisplay(true);
        }
    }

    /// Clips subviews to the rounded bounds.
    pub(crate) fn set_clips(&self, clips: bool) {
        if let Some(layer) = self.layer() {
            layer.setMasksToBounds(clips);
        }
    }

    /// Marks the surface as floating. In Paper it casts the one brand shadow; in
    /// Ink it gets a `rule` hairline instead. Animates inside an animation group.
    pub(crate) fn set_shadow(&self, on: bool) {
        if self.ivars().shadow.replace(on) == on {
            return;
        }
        let dark = is_dark(&self.effectiveAppearance());
        if let Some(layer) = self.layer() {
            layer.setShadowOpacity(if on && !dark { SHADOW_OPACITY } else { 0.0 });
        }
        if on {
            self.update_shadow_path();
        }
        self.setNeedsDisplay(true);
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
        let color = fill.token().map(|(c, a)| resolved(c, dark, a));
        layer.setBackgroundColor(color.map(|c| c.CGColor()).as_deref());
        layer.setCornerRadius(self.ivars().radius.get());

        let floating = self.ivars().shadow.get();
        let border = if let Fill::Mark { solid: false } = fill {
            Some(Outline {
                color: Color::Ink,
                width: MARK_RING,
            })
        } else if let Some(outline) = self.ivars().outline.get() {
            Some(outline)
        } else if floating && dark {
            // Ink has no shadows. A hairline lifts floating surfaces instead.
            Some(Outline {
                color: Color::Rule,
                width: HAIRLINE,
            })
        } else {
            None
        };
        match border {
            Some(o) => {
                layer.setBorderWidth(o.width);
                layer.setBorderColor(Some(&resolved(o.color, dark, 1.0).CGColor()));
            }
            None => layer.setBorderWidth(0.0),
        }

        if floating && !dark {
            layer.setShadowColor(Some(&srgb(shadow::COLOR, 1.0).CGColor()));
            // Core Animation's radius is about half a CSS blur.
            layer.setShadowRadius(shadow::BLUR / 2.0);
            // Layers are not flipped, so a downward shadow has a negative y.
            layer.setShadowOffset(CGSize::new(0.0, -shadow::Y));
            layer.setShadowOpacity(SHADOW_OPACITY);
            self.update_shadow_path();
        } else {
            layer.setShadowOpacity(0.0);
        }
    }
}

/// The brand shadow's opacity as Core Animation wants it.
#[allow(clippy::cast_possible_truncation)]
const SHADOW_OPACITY: f32 = shadow::OPACITY as f32;
