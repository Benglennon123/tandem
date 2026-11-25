//! Shared helpers: labels, geometry conversion and animation.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::{
    NSAnimationContext, NSColor, NSFont, NSFontManager, NSFontTraitMask, NSFontWeightMedium,
    NSFontWeightRegular, NSFontWeightSemibold, NSImage, NSImageSymbolConfiguration, NSImageView,
    NSLineBreakMode, NSTextAlignment, NSTextField, NSView, NSWorkspace,
};
use objc2_foundation::NSNumber;
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{CABasicAnimation, CAMediaTiming as _, CAMediaTimingFunction};

use crate::model::layout::Rect;

/// Collapsing or expanding the sidebar.
pub(crate) const COMPACT_DURATION: f64 = 0.34;
/// The sidebar peeking in or out.
pub(crate) const PEEK_DURATION: f64 = 0.24;
/// Sliding between spaces.
pub(crate) const SPACE_DURATION: f64 = 0.38;
/// Rows moving after a close, reorder or new tab.
pub(crate) const ROWS_DURATION: f64 = 0.22;
/// Fading things in.
pub(crate) const FADE_DURATION: f64 = 0.12;

/// Font weights the chrome uses.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Weight {
    /// Body text.
    Regular,
    /// Slight emphasis.
    Medium,
    /// Headings and badges.
    Semibold,
}

/// Converts a model rectangle to an AppKit one. Views are flipped, so no y flip is needed.
pub(crate) fn ns_rect(r: Rect) -> NSRect {
    NSRect::new(NSPoint::new(r.x, r.y), NSSize::new(r.width, r.height))
}

/// The brand typeface, in order of preference. The system font stands in when
/// none is installed.
const BRAND_FAMILIES: [&str; 3] = ["Google Sans", "Google Sans Text", "Google Sans Flex"];

impl Weight {
    /// The AppKit system font weight.
    fn system(self) -> f64 {
        // SAFETY: reading immutable framework constants.
        unsafe {
            match self {
                Self::Regular => NSFontWeightRegular,
                Self::Medium => NSFontWeightMedium,
                Self::Semibold => NSFontWeightSemibold,
            }
        }
    }

    /// The `NSFontManager` weight, on its 0 to 15 scale.
    fn manager(self) -> isize {
        match self {
            Self::Regular => 5,
            Self::Medium => 6,
            Self::Semibold => 8,
        }
    }
}

/// The chrome's font: the brand typeface when installed, else the system font.
pub(crate) fn font(mtm: MainThreadMarker, size: f64, weight: Weight) -> Retained<NSFont> {
    let manager = NSFontManager::sharedFontManager(mtm);
    BRAND_FAMILIES
        .iter()
        .find_map(|family| {
            manager.fontWithFamily_traits_weight_size(
                &NSString::from_str(family),
                NSFontTraitMask::empty(),
                weight.manager(),
                size,
            )
        })
        .unwrap_or_else(|| NSFont::systemFontOfSize_weight(size, weight.system()))
}

/// An SF Symbol, sized for the chrome. `None` if the system lacks the symbol.
pub(crate) fn symbol(name: &str, size: f64, weight: Weight) -> Option<Retained<NSImage>> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        None,
    )?;
    let config =
        NSImageSymbolConfiguration::configurationWithPointSize_weight(size, weight.system());
    image.imageWithSymbolConfiguration(&config)
}

/// An image view showing an SF Symbol in a tint colour.
pub(crate) fn symbol_view(
    mtm: MainThreadMarker,
    name: &str,
    size: f64,
    weight: Weight,
    tint: &NSColor,
) -> Retained<NSImageView> {
    let view = NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO);
    view.setImage(symbol(name, size, weight).as_deref());
    view.setContentTintColor(Some(tint));
    view
}

/// A non-editable, single-line label with tail truncation.
pub(crate) fn label(
    mtm: MainThreadMarker,
    text: &str,
    size: f64,
    weight: Weight,
    color: &NSColor,
) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    field.setFont(Some(&font(mtm, size, weight)));
    field.setTextColor(Some(color));
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    field.setSelectable(false);
    field
}

/// Centres a label vertically in a box of height `height`, starting at `x` with width `width`.
pub(crate) fn place_label(label: &NSView, x: f64, width: f64, height: f64) {
    let h = label.intrinsicContentSize().height.ceil();
    label.setFrame(NSRect::new(
        NSPoint::new(x, ((height - h) / 2.0).round()),
        NSSize::new(width.max(0.0), h),
    ));
}

/// Width a label needs to show its text in full.
pub(crate) fn text_width(label: &NSTextField) -> f64 {
    label
        .cell()
        .map_or(0.0, |cell| cell.cellSize().width.ceil())
}

/// Centres text in a label.
pub(crate) fn center_text(label: &NSTextField) {
    label.setAlignment(NSTextAlignment::Center);
}

/// Sets a label's text only when it changed, so AppKit does not redraw for nothing.
pub(crate) fn set_text(label: &NSTextField, text: &str) {
    if label.stringValue().to_string() != text {
        label.setStringValue(&NSString::from_str(text));
    }
}

/// True when the human asked the system to reduce motion.
pub(crate) fn reduce_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// Runs `f` inside a Core Animation group. Frame, alpha, radius and shadow
/// changes made by `f` on layer-backed views animate on the render server, so
/// the main thread does no per-frame work. A zero duration applies them at once.
pub(crate) fn animate(duration: f64, f: impl FnOnce()) {
    NSAnimationContext::beginGrouping();
    let ctx = NSAnimationContext::currentContext();
    let on = duration > 0.0;
    ctx.setDuration(if on { duration } else { 0.0 });
    ctx.setAllowsImplicitAnimation(on);
    if on {
        // A soft ease out: quick to respond, slow to settle.
        let curve = CAMediaTimingFunction::functionWithControlPoints(0.2, 0.9, 0.3, 1.0);
        ctx.setTimingFunction(Some(&curve));
    }
    f();
    NSAnimationContext::endGrouping();
}

/// Key of the pulse animation on a layer.
const PULSE_KEY: &str = "tandem.pulse";

/// Starts or stops a slow breathing pulse on a view's opacity. Used for the dot
/// that shows an agent is at work. Reduce Motion keeps the dot still.
pub(crate) fn pulse(view: &NSView, on: bool) {
    let Some(layer) = view.layer() else { return };
    let key = NSString::from_str(PULSE_KEY);
    if !on || reduce_motion() {
        layer.removeAnimationForKey(&key);
        return;
    }
    // SAFETY: reads the layer's own animation by key on the main thread.
    if unsafe { layer.animationForKey(&key) }.is_some() {
        return;
    }
    let anim = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str("opacity")));
    // SAFETY: NSNumber is a valid value for an opacity animation.
    unsafe {
        anim.setFromValue(Some(&NSNumber::new_f64(1.0)));
        anim.setToValue(Some(&NSNumber::new_f64(0.25)));
    }
    anim.setDuration(0.9);
    anim.setAutoreverses(true);
    anim.setRepeatCount(f32::INFINITY);
    let curve = CAMediaTimingFunction::functionWithControlPoints(0.4, 0.0, 0.6, 1.0);
    anim.setTimingFunction(Some(&curve));
    layer.addAnimation_forKey(&anim, Some(&key));
}
