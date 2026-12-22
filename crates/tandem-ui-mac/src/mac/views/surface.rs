//! [`Surface`]: a layer-backed view drawn from brand tokens.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAppearanceCustomization, NSColor, NSResponder, NSView};
use objc2_core_foundation::{CFRetained, CGSize};
use objc2_core_graphics::CGPath;
use objc2_foundation::{NSArray, NSObject, NSPoint, NSRect, NSSize};
use objc2_quartz_core::{CALayer, kCACornerCurveContinuous};

use super::{glow, hit_answer};
use crate::mac::style::{is_dark, resolved, srgb};
use crate::model::access::Access;
use crate::model::pointer::HitRule;
use crate::tokens::{Accent, Color, HAIRLINE, Rgb, TILE_REST, motion, shadow};

/// What a [`Surface`] paints. Every fill is a brand token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fill {
    /// Nothing. Still clips and casts a shadow if asked.
    Clear,
    /// The window and sidebar background.
    Paper,
    /// The window and sidebar background of a private window.
    PrivatePaper,
    /// A raised surface: the command bar and the control pill.
    Sheet,
    /// The page's own color, showing through the active tab. The one fill that is no
    /// token: it is the page, not tandem.
    Seen(Rgb),
    /// A tab row.
    Row {
        /// The row's tab is active.
        selected: bool,
        /// The pointer is over it.
        hovered: bool,
    },
    /// A tile in the Essentials grid. Tinted at rest, so it reads as a tile.
    Tile {
        /// The tile's tab is active.
        selected: bool,
        /// The pointer is over it.
        hovered: bool,
    },
    /// The card behind the two rows of a split. Tinted as a tile at rest.
    Group,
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
    /// The edge of a floating surface that something runs across: a `rule` hairline
    /// in Ink, and nothing in Paper, where the shadow lifts it.
    FloatEdge,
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
    /// The flat `paper` scrim behind a card that covers the page.
    Scrim,
    /// The lighter `paper` scrim behind a Glance, which leaves the page in view.
    GlanceScrim,
    /// The `wash` header bar of a card floating over the page, such as Glance.
    Bar,
    /// A quiet `wash` tag on the tool shelf, such as "Alpha".
    Tag,
    /// One agent accent, whichever is chosen. For the accent picker's previews.
    Swatch(Accent),
    /// A quiet button on the control pill and its cards: clear at rest.
    Ghost {
        /// The pointer is over it.
        hovered: bool,
        /// It is held down.
        pressed: bool,
        /// What it opens is open.
        on: bool,
    },
    /// A quieter button that still reads as a button: on `wash` at rest.
    Wash {
        /// The pointer is over it.
        hovered: bool,
        /// It is held down.
        pressed: bool,
    },
    /// The one strong button on a surface, filled with ink.
    Primary {
        /// The pointer is over it.
        hovered: bool,
        /// It is held down.
        pressed: bool,
    },
    /// A thin track, such as the replay's progress, in `rule`.
    Track,
    /// The `paper` that dims the page behind the replay, deeper than [`Fill::Scrim`].
    Dim,
}

/// Opacity of `wash` on a row the pointer is over but that is not selected,
/// so hover reads lighter than selection.
const HOVER_WASH: f64 = 0.6;

/// The tone a small button dips to when pressed.
const PRESSED: Color = Color::Rule;

/// Opacity of a primary button's ink under the pointer, so it lifts a little.
const PRIMARY_HOVER: f64 = 0.86;

/// Opacity of a primary button's ink while held.
const PRIMARY_PRESSED: f64 = 0.72;

impl Fill {
    /// The color this fill paints in one appearance, or `None` for nothing.
    fn color(self, dark: bool) -> Option<Retained<NSColor>> {
        match self {
            Self::Swatch(accent) => Some(srgb(accent.pair().pick(dark), 1.0)),
            Self::Seen(page) => Some(srgb(page, 1.0)),
            Self::FloatEdge if !dark => None,
            _ => self.token().map(|(c, a)| resolved(c, dark, a)),
        }
    }

    /// The token and opacity this fill paints, or `None` for nothing.
    fn token(self) -> Option<(Color, f64)> {
        match self {
            Self::Clear
            | Self::Swatch(_)
            | Self::Seen(_)
            | Self::Row {
                selected: false,
                hovered: false,
            }
            | Self::Result { selected: false }
            | Self::Tool { hovered: false }
            | Self::Ghost {
                hovered: false,
                pressed: false,
                on: false,
            } => None,
            Self::Paper => Some((Color::Paper, 1.0)),
            Self::Scrim => Some((Color::Paper, crate::tokens::prompt::SCRIM_OPACITY)),
            Self::GlanceScrim => Some((Color::Paper, crate::tokens::glance::SCRIM_OPACITY)),
            Self::Dim => Some((Color::Paper, crate::tokens::replay::DIM)),
            Self::PrivatePaper => Some((Color::PrivatePaper, 1.0)),
            // A selected row is cut from the page: the same sheet, joined to it.
            Self::Sheet | Self::Address { hovered: false } | Self::Row { selected: true, .. } => {
                Some((Color::Sheet, 1.0))
            }
            // The page sheet, and the veil over a browser before its first page.
            Self::Page => Some((crate::model::page::BACKGROUND, 1.0)),
            Self::Result { selected: true }
            | Self::Tool { hovered: true }
            | Self::Address { hovered: true }
            | Self::Tile { selected: true, .. }
            | Self::Tile { hovered: true, .. }
            | Self::Bar
            | Self::Tag => Some((Color::Wash, 1.0)),
            Self::Tile { .. } | Self::Group => Some((Color::Wash, TILE_REST)),
            Self::Row { hovered: true, .. } => Some((Color::Wash, HOVER_WASH)),
            Self::Badge | Self::Separator | Self::FloatEdge => Some((Color::Rule, 1.0)),
            Self::Dot { active: true } | Self::AgentBadge => Some((Color::Ink, 1.0)),
            Self::Dot { active: false } => Some((Color::Ink3, 1.0)),
            Self::Status(color) => Some((color, 1.0)),
            Self::Ghost { pressed: true, .. } | Self::Track => Some((Color::Rule, 1.0)),
            Self::Ghost { on: true, .. } => Some((Color::Wash, 1.0)),
            Self::Ghost { .. } => Some((Color::Wash, HOVER_WASH)),
            Self::Wash { pressed: true, .. } => Some((Color::Rule, 1.0)),
            Self::Wash { hovered: true, .. } => Some((Color::Rule, HOVER_WASH)),
            Self::Wash { .. } => Some((Color::Wash, 1.0)),
            Self::Primary { pressed: true, .. } => Some((Color::Ink, PRIMARY_PRESSED)),
            Self::Primary { hovered: true, .. } => Some((Color::Ink, PRIMARY_HOVER)),
            Self::Primary { .. } => Some((Color::Ink, 1.0)),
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

/// Where VoiceOver's press lands on a [`Surface`] that is one control.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PressAt {
    /// The middle.
    Middle,
    /// This far in from the right edge, half way down: a button at a row's end.
    FromRight(f64),
}

/// Instance variables of [`Surface`].
pub(crate) struct SurfaceIvars {
    fill: Cell<Fill>,
    /// The lit fill to fade from when next drawn, once the pointer left.
    fading: Cell<Option<Fill>>,
    radius: Cell<f64>,
    shadow: Cell<bool>,
    /// The part of the shape that casts no shadow, in the surface's coordinates.
    notch: RefCell<Option<CFRetained<CGPath>>>,
    outline: Cell<Option<Outline>>,
    passive: Cell<bool>,
    /// Set while VoiceOver sees this surface as one control: where a press lands.
    /// See `mac::access`.
    press: Cell<Option<PressAt>>,
    /// What VoiceOver was last told about this surface, so unchanged renders
    /// skip AppKit.
    access: RefCell<Option<Access>>,
    /// VoiceOver sees nothing in this surface, as a space off screen.
    quiet: Cell<bool>,
}

define_class!(
    // SAFETY: NSView may be subclassed. Every override below matches AppKit's
    // signature, and the ivars are plain `Cell`s and `RefCell`s.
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

        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            let rule = if self.ivars().passive.get() {
                HitRule::Decoration
            } else {
                HitRule::Plain
            };
            // SAFETY: calls NSView's own hitTest: with the same argument.
            hit_answer(self, rule.step(true, false), || unsafe {
                msg_send![super(self), hitTest: point]
            })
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

        // VoiceOver and Full Keyboard Access press a control through these. A
        // surface that is one control answers with a click where the pointer would
        // click, so the action runs the same code as the mouse.
        #[unsafe(method(accessibilityPerformPress))]
        fn ax_press(&self) -> bool {
            self.ivars()
                .press
                .get()
                .is_some_and(|at| crate::mac::access::click(self, self.press_point(at), false))
        }

        #[unsafe(method(accessibilityPerformShowMenu))]
        fn ax_show_menu(&self) -> bool {
            self.ivars().press.get().is_some() && crate::mac::access::click(self, self.middle(), true)
        }

        // One control reads as one thing: its labels and icons stay out of the tree.
        #[unsafe(method(accessibilityChildren))]
        fn ax_children(&self) -> *mut NSArray {
            if self.ivars().press.get().is_some() || self.ivars().quiet.get() {
                return Retained::autorelease_return(NSArray::new());
            }
            // SAFETY: calls NSView's own accessibilityChildren.
            unsafe { msg_send![super(self), accessibilityChildren] }
        }

        #[unsafe(method(accessibilityHitTest:))]
        fn ax_hit_test(&self, point: NSPoint) -> *mut AnyObject {
            if self.ivars().press.get().is_some() {
                return std::ptr::from_ref::<Self>(self).cast_mut().cast();
            }
            // SAFETY: calls NSView's own accessibilityHitTest: with the same argument.
            unsafe { msg_send![super(self), accessibilityHitTest: point] }
        }
    }

    unsafe impl NSObjectProtocol for Surface {}
);

impl Surface {
    /// Creates a layer-backed surface.
    pub(crate) fn new(mtm: MainThreadMarker, fill: Fill, radius: f64) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(SurfaceIvars {
            fill: Cell::new(fill),
            fading: Cell::new(None),
            radius: Cell::new(radius),
            shadow: Cell::new(false),
            notch: RefCell::new(None),
            outline: Cell::new(None),
            passive: Cell::new(false),
            press: Cell::new(None),
            access: RefCell::new(None),
            quiet: Cell::new(false),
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

    /// Creates a surface that only paints. Clicks and scrolls always fall
    /// through it to the views below, even while it is faded out. Use this for
    /// anything laid over the page that the human never clicks: pills, badges,
    /// toasts and bands.
    pub(crate) fn decoration(mtm: MainThreadMarker, fill: Fill, radius: f64) -> Retained<Self> {
        let this = Self::new(mtm, fill, radius);
        this.set_passive(true);
        this
    }

    /// Changes what the surface paints. Cheap when nothing changed. Shows in the
    /// next frame, except that a fill the pointer left fades out, see `glow`.
    pub(crate) fn set_fill(&self, fill: Fill) {
        let old = self.ivars().fill.replace(fill);
        if old == fill {
            return;
        }
        let fades = old.fades_to(fill);
        self.ivars().fading.set(fades.then_some(old));
        if !fades && let Some(layer) = self.layer() {
            glow::stop_fade(&layer);
        }
        self.setNeedsDisplay(true);
    }

    /// Answers a press in the same frame: the surface dips to the pressed tone,
    /// then eases back to its fill over `base`.
    pub(crate) fn press(&self) {
        let Some(layer) = self.layer() else { return };
        let dark = is_dark(&self.effectiveAppearance());
        let rest = self.ivars().fill.get().color(dark);
        let rest = rest.unwrap_or_else(|| resolved(PRESSED, dark, 0.0));
        glow::press(
            &layer,
            &resolved(PRESSED, dark, 1.0).CGColor(),
            &rest.CGColor(),
            motion::BASE,
        );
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

    /// Shows the surface only through `mask`, in the surface's own coordinates, or
    /// whole again with `None`.
    pub(crate) fn set_mask(&self, mask: Option<&CALayer>) {
        if let Some(layer) = self.layer() {
            // SAFETY: the mask is no layer's sublayer, and masks only this one.
            unsafe { layer.setMask(mask) };
        }
    }

    /// Draws an outline in a token color. `None` removes it.
    pub(crate) fn set_outline(&self, outline: Option<Outline>) {
        if self.ivars().outline.replace(outline) != outline {
            self.setNeedsDisplay(true);
        }
    }

    /// Lets every click and scroll fall through to the views below, as for a
    /// surface that only paints over them.
    pub(crate) fn set_passive(&self, passive: bool) {
        self.ivars().passive.set(passive);
    }

    /// Makes the surface one control to VoiceOver, pressed at `at`, or a plain
    /// view again with `None`. `mac::access` calls it.
    pub(crate) fn set_press(&self, at: Option<PressAt>) {
        self.ivars().press.set(at);
    }

    /// Hides the surface and everything in it from VoiceOver, or shows it again.
    pub(crate) fn set_quiet(&self, quiet: bool) {
        self.ivars().quiet.set(quiet);
    }

    /// Keeps `access` as what VoiceOver was told. True when it changed.
    pub(crate) fn swap_access(&self, access: Option<&Access>) -> bool {
        let mut held = self.ivars().access.borrow_mut();
        if held.as_ref() == access {
            return false;
        }
        *held = access.cloned();
        true
    }

    /// The middle of the surface, in its own coordinates.
    pub(crate) fn middle(&self) -> NSPoint {
        self.press_point(PressAt::Middle)
    }

    /// Where `at` falls on the surface now, in its own coordinates.
    pub(crate) fn press_point(&self, at: PressAt) -> NSPoint {
        let size = self.bounds().size;
        let y = size.height / 2.0;
        match at {
            PressAt::Middle => NSPoint::new(size.width / 2.0, y),
            PressAt::FromRight(inset) => NSPoint::new((size.width - inset).max(0.0), y),
        }
    }

    /// True when clicks and scrolls fall through to the views below.
    pub(crate) fn is_passive(&self) -> bool {
        self.ivars().passive.get()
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

    /// Cuts `notch` out of the shape that casts the shadow, or nothing.
    pub(crate) fn set_shadow_notch(&self, notch: Option<CFRetained<CGPath>>) {
        self.ivars().notch.replace(notch);
        if self.ivars().shadow.get() {
            self.update_shadow_path();
        }
    }

    fn update_shadow_path(&self) {
        let Some(layer) = self.layer() else { return };
        let radius = self.ivars().radius.get();
        // SAFETY: a null transform is allowed and means identity.
        let path =
            unsafe { CGPath::with_rounded_rect(self.bounds(), radius, radius, std::ptr::null()) };
        let notched = self.ivars().notch.borrow().as_ref().and_then(|notch| {
            CGPath::new_copy_by_subtracting_path(Some(&path), Some(notch), false)
        });
        layer.setShadowPath(Some(notched.as_ref().unwrap_or(&path)));
    }

    fn apply(&self) {
        let Some(layer) = self.layer() else { return };
        let dark = is_dark(&self.effectiveAppearance());
        let fill = self.ivars().fill.get();
        let color = fill.color(dark);
        if let Some((lit, alpha)) = self.ivars().fading.take().and_then(Fill::token) {
            // Back to nothing is the lit color fading, not a fade through black.
            let (rest, rest_alpha) = fill.token().unwrap_or((lit, 0.0));
            glow::fade(
                &layer,
                &resolved(lit, dark, alpha).CGColor(),
                &resolved(rest, dark, rest_alpha).CGColor(),
                motion::FAST,
            );
        }
        layer.setBackgroundColor(color.map(|c| c.CGColor()).as_deref());
        layer.setCornerRadius(self.ivars().radius.get());

        let floating = self.ivars().shadow.get();
        let border = if let Some(outline) = self.ivars().outline.get() {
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
