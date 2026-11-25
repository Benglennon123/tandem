//! Shared helpers: labels, geometry conversion and animation.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAnimationContext, NSColor, NSFont, NSFontWeightMedium, NSFontWeightRegular,
    NSFontWeightSemibold, NSLineBreakMode, NSTextAlignment, NSTextField, NSView, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::CAMediaTimingFunction;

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

/// A non-editable, single-line label with tail truncation.
pub(crate) fn label(
    mtm: MainThreadMarker,
    text: &str,
    size: f64,
    weight: Weight,
    color: &NSColor,
) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    // SAFETY: reading immutable framework constants.
    let weight = unsafe {
        match weight {
            Weight::Regular => NSFontWeightRegular,
            Weight::Medium => NSFontWeightMedium,
            Weight::Semibold => NSFontWeightSemibold,
        }
    };
    field.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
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
