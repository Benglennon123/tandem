//! The brand tokens in AppKit terms, plus shared helpers for labels, geometry
//! and animation.
//!
//! Colors come from [`crate::tokens`] as dynamic `NSColor`s, so every label and
//! icon follows the system appearance: Paper in light, Ink in dark. Fonts prefer
//! the brand typefaces when installed and fall back to the system ones.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::{
    NSAnimationContext, NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSColor,
    NSFont, NSFontManager, NSFontTraitMask, NSFontWeightMedium, NSFontWeightRegular, NSImage,
    NSImageSymbolConfiguration, NSImageView, NSLineBreakMode, NSTextAlignment, NSTextField, NSView,
    NSWorkspace,
};
use objc2_foundation::{NSArray, NSNumber, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{
    CABasicAnimation, CAKeyframeAnimation, CAMediaTiming as _, CAMediaTimingFunction,
};

use super::views::Surface;
use crate::model::layout::Rect;
use crate::tokens::motion::Ease;
use crate::tokens::{AGENT_ACCENT, Accent, Color, Face, Pair, Rgb, TypeStyle, Weight, motion};

/// Collapsing or expanding the sidebar. A `layout` motion.
pub(crate) const COMPACT_DURATION: f64 = motion::LAYOUT_MIN;
/// The sidebar peeking in or out. A `layout` motion.
pub(crate) const PEEK_DURATION: f64 = motion::LAYOUT_MIN;
/// Sliding between spaces. A `layout` motion.
pub(crate) const SPACE_DURATION: f64 = motion::LAYOUT_MIN;
/// Rows moving after a close, reorder or new tab.
pub(crate) const ROWS_DURATION: f64 = motion::BASE;
/// Fading things in.
pub(crate) const FADE_DURATION: f64 = motion::FAST;

// The compact duration must stay inside the brand's layout range.
const _: () =
    assert!(COMPACT_DURATION >= motion::LAYOUT_MIN && COMPACT_DURATION <= motion::LAYOUT_MAX);

/// Converts a model rectangle to an AppKit one. Views are flipped, so no y flip is needed.
pub(crate) fn ns_rect(r: Rect) -> NSRect {
    NSRect::new(NSPoint::new(r.x, r.y), NSSize::new(r.width, r.height))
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

/// A fixed sRGB color with an alpha.
pub(crate) fn srgb(rgb: Rgb, alpha: f64) -> Retained<NSColor> {
    let (r, g, b) = rgb.unit();
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, alpha)
}

/// A token's value for one appearance. Layers need this: a `CGColor` does not
/// follow the appearance by itself.
pub(crate) fn resolved(color: Color, dark: bool, alpha: f64) -> Retained<NSColor> {
    srgb(pair_of(color).pick(dark), alpha)
}

/// A token's light and dark values, with the chosen accent for [`Color::Accent`].
fn pair_of(color: Color) -> Pair {
    match color {
        Color::Accent => ACCENT.get().pair(),
        other => other.pair_for(increase_contrast()),
    }
}

/// True when the human asked the system for more contrast. The quiet tokens
/// step up then. Turning it on or off changes every view's effective appearance,
/// so views draw again with the new values.
pub(crate) fn increase_contrast() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast()
}

/// Sets the agent accent the chrome draws with. Views pick it up when they
/// next draw. Main thread only.
pub(crate) fn set_accent(accent: Accent) {
    ACCENT.set(accent);
}

thread_local! {
    /// The agent accent in use. Read on the main thread, where views draw.
    static ACCENT: Cell<Accent> = const { Cell::new(AGENT_ACCENT) };
    /// Dynamic colors, built once per token.
    static COLORS: RefCell<HashMap<Color, Retained<NSColor>>> = RefCell::new(HashMap::new());
}

/// A token as a dynamic color that switches between Paper and Ink with the
/// appearance it is drawn in. Use it for text and icon tints.
pub(crate) fn color(token: Color) -> Retained<NSColor> {
    COLORS.with(|cache| {
        cache
            .borrow_mut()
            .entry(token)
            .or_insert_with(|| dynamic(token))
            .clone()
    })
}

fn dynamic(token: Color) -> Retained<NSColor> {
    // The accent can change while the app runs, so its color holds every accent
    // and picks the current one each time it draws.
    let pairs: Vec<(Retained<NSColor>, Retained<NSColor>)> = if token == Color::Accent {
        Accent::ALL
            .iter()
            .map(|a| (srgb(a.pair().light, 1.0), srgb(a.pair().dark, 1.0)))
            .collect()
    } else {
        // The plain values, then the Increase Contrast ones.
        [token.pair(), token.contrast_pair()]
            .iter()
            .map(|p| (srgb(p.light, 1.0), srgb(p.dark, 1.0)))
            .collect()
    };
    let accent = token == Color::Accent;
    let provider = RcBlock::new(
        move |appearance: NonNull<NSAppearance>| -> NonNull<NSColor> {
            // SAFETY: AppKit passes a valid appearance for the duration of the call.
            let appearance = unsafe { appearance.as_ref() };
            let index = if accent {
                let current = ACCENT.get();
                Accent::ALL.iter().position(|a| *a == current).unwrap_or(0)
            } else {
                usize::from(increase_contrast())
            };
            let (light, dark) = &pairs[index.min(pairs.len() - 1)];
            let pick = if is_dark(appearance) { dark } else { light };
            NonNull::from(&**pick)
        },
    );
    // SAFETY: the block returns a pointer to a color it owns. The block lives as
    // long as the dynamic color that holds it, so the pointer stays valid.
    unsafe { NSColor::colorWithName_dynamicProvider(None, &provider) }
}

/// The interface typeface. The app bundles it under `Resources/Fonts`. The
/// system font stands in when it is missing, as in an unbundled dev build.
const UI_FAMILIES: [&str; 1] = ["Geist"];

/// The display serif. When it is not installed, the system's own serif, New
/// York, stands in, then Georgia.
const DISPLAY_FAMILIES: [&str; 1] = ["Newsreader"];

/// The agent's typeface, bundled beside the interface one. SF Mono stands in
/// when it is missing.
const MONO_FAMILIES: [&str; 1] = ["Geist Mono"];

/// The AppKit system font weight.
fn system_weight(weight: Weight) -> f64 {
    // SAFETY: reading immutable framework constants.
    unsafe {
        match weight {
            Weight::Regular => NSFontWeightRegular,
            Weight::Medium => NSFontWeightMedium,
        }
    }
}

/// The `NSFontManager` weight, on its 0 to 15 scale.
fn manager_weight(weight: Weight) -> isize {
    match weight {
        Weight::Regular => 5,
        Weight::Medium => 6,
    }
}

/// What a symbol is cached by: its name, size in bits, and weight.
type SymbolKey = (String, u64, Weight);

thread_local! {
    /// Fonts already resolved, by face, size and weight. Each label asks, and
    /// finding the family can try several that are not installed. A font
    /// installed while tandem runs shows from the next launch.
    static FONTS: RefCell<HashMap<(Face, u64, Weight), Retained<NSFont>>> =
        RefCell::new(HashMap::new());
    /// SF Symbols already made, by name, size and weight. Every tab row asks for
    /// the same few. Images are only ever set on views, never changed, so one
    /// can be shared.
    static SYMBOLS: RefCell<HashMap<SymbolKey, Option<Retained<NSImage>>>> =
        RefCell::new(HashMap::new());
}

/// A font from the type scale in a face: the brand typeface when installed,
/// else the system one.
pub(crate) fn font(mtm: MainThreadMarker, style: TypeStyle, face: Face) -> Retained<NSFont> {
    font_with(mtm, style.size, style.weight, face)
}

/// Like [`font`] with a size off the scale, for marks drawn inside small shapes.
pub(crate) fn font_with(
    mtm: MainThreadMarker,
    size: f64,
    weight: Weight,
    face: Face,
) -> Retained<NSFont> {
    let key = (face, size.to_bits(), weight);
    if let Some(font) = FONTS.with(|f| f.borrow().get(&key).cloned()) {
        return font;
    }
    let font = resolve_font(mtm, size, weight, face);
    FONTS.with(|f| f.borrow_mut().insert(key, font.clone()));
    font
}

/// Finds the font for [`font_with`], uncached.
fn resolve_font(mtm: MainThreadMarker, size: f64, weight: Weight, face: Face) -> Retained<NSFont> {
    let families: &[&str] = match face {
        Face::Ui => &UI_FAMILIES,
        Face::Mono => &MONO_FAMILIES,
        Face::Display => &DISPLAY_FAMILIES,
    };
    let manager = NSFontManager::sharedFontManager(mtm);
    families
        .iter()
        .find_map(|family| {
            manager.fontWithFamily_traits_weight_size(
                &NSString::from_str(family),
                NSFontTraitMask::empty(),
                manager_weight(weight),
                size,
            )
        })
        .or_else(|| {
            (face == Face::Display)
                .then(|| system_serif(size, weight))
                .flatten()
        })
        .unwrap_or_else(|| match face {
            Face::Ui | Face::Display => {
                NSFont::systemFontOfSize_weight(size, system_weight(weight))
            }
            Face::Mono => NSFont::monospacedSystemFontOfSize_weight(size, system_weight(weight)),
        })
}

/// The system's serif, New York, or Georgia where it is missing.
fn system_serif(size: f64, weight: Weight) -> Option<Retained<NSFont>> {
    use objc2_app_kit::NSFontDescriptorSystemDesignSerif;
    let base = NSFont::systemFontOfSize_weight(size, system_weight(weight));
    // SAFETY: reading an immutable framework constant.
    let serif = unsafe { NSFontDescriptorSystemDesignSerif };
    base.fontDescriptor()
        .fontDescriptorWithDesign(serif)
        .and_then(|d| NSFont::fontWithDescriptor_size(&d, size))
        .or_else(|| NSFont::fontWithName_size(&NSString::from_str("Georgia"), size))
}

/// An SF Symbol, sized for the chrome. `None` if the system lacks the symbol.
pub(crate) fn symbol(name: &str, size: f64, weight: Weight) -> Option<Retained<NSImage>> {
    let key = (name.to_owned(), size.to_bits(), weight);
    if let Some(image) = SYMBOLS.with(|s| s.borrow().get(&key).cloned()) {
        return image;
    }
    let image = make_symbol(name, size, weight);
    SYMBOLS.with(|s| s.borrow_mut().insert(key, image.clone()));
    image
}

/// Makes the image for [`symbol`], uncached.
fn make_symbol(name: &str, size: f64, weight: Weight) -> Option<Retained<NSImage>> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        None,
    )?;
    let config =
        NSImageSymbolConfiguration::configurationWithPointSize_weight(size, system_weight(weight));
    image.imageWithSymbolConfiguration(&config)
}

/// An image view showing an SF Symbol in a token color.
pub(crate) fn symbol_view(
    mtm: MainThreadMarker,
    name: &str,
    size: f64,
    weight: Weight,
    tint: Color,
) -> Retained<NSImageView> {
    let view = NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO);
    view.setImage(symbol(name, size, weight).as_deref());
    view.setContentTintColor(Some(&color(tint)));
    view
}

/// A non-editable, single-line label with tail truncation.
pub(crate) fn label(
    mtm: MainThreadMarker,
    text: &str,
    style: TypeStyle,
    face: Face,
    tint: Color,
) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    field.setFont(Some(&font(mtm, style, face)));
    field.setTextColor(Some(&color(tint)));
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

/// True when see-through surfaces should be solid: the human asked macOS for less
/// transparency, or for more contrast.
pub(crate) fn wants_solid() -> bool {
    increase_contrast()
        || NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency()
}

/// Runs `f` inside a Core Animation group. Frame, alpha, radius and shadow
/// changes made by `f` on layer-backed views animate on the render server, so
/// the main thread does no per-frame work. A zero duration applies them at once.
/// Eases out, for things that enter.
pub(crate) fn animate(duration: f64, f: impl FnOnce()) {
    animate_with(duration, Ease::Out, f, None);
}

/// Like [`animate`], with the given curve.
pub(crate) fn animate_eased(duration: f64, ease: Ease, f: impl FnOnce()) {
    animate_with(duration, ease, f, None);
}

/// Like [`animate_eased`], then runs `done` once the changes finish animating.
pub(crate) fn animate_then(duration: f64, ease: Ease, f: impl FnOnce(), done: impl Fn() + 'static) {
    let done = RcBlock::new(done);
    animate_with(duration, ease, f, Some(&done));
}

fn animate_with(
    duration: f64,
    ease: Ease,
    f: impl FnOnce(),
    done: Option<&block2::DynBlock<dyn Fn()>>,
) {
    NSAnimationContext::beginGrouping();
    let ctx = NSAnimationContext::currentContext();
    ctx.setCompletionHandler(done);
    let on = duration > 0.0;
    ctx.setDuration(if on { duration } else { 0.0 });
    ctx.setAllowsImplicitAnimation(on);
    if on {
        let (x1, y1, x2, y2) = ease.points();
        let curve = CAMediaTimingFunction::functionWithControlPoints(x1, y1, x2, y2);
        ctx.setTimingFunction(Some(&curve));
    }
    f();
    NSAnimationContext::endGrouping();
}

/// Fades a view in from nothing over `fast`, on the render server. Its own alpha
/// is left alone.
pub(crate) fn appear(view: &NSView) {
    let Some(layer) = view.layer() else { return };
    let anim = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str("opacity")));
    // SAFETY: NSNumber is a valid value for an opacity animation.
    unsafe { anim.setFromValue(Some(&NSNumber::new_f64(0.0))) };
    anim.setDuration(motion::FAST);
    layer.addAnimation_forKey(&anim, Some(&NSString::from_str("tandem.appear")));
}

/// Key of the breathing animation on a layer.
const BREATHE_KEY: &str = "tandem.breathe";

/// Lowest opacity of the working dot mid-breath. High enough that it never
/// reads as a blink.
const BREATHE_LOW: f64 = 0.35;

/// Starts or stops the slow breath on a view's opacity: the dot that shows an
/// agent is at work. One full breath takes [`motion::BREATHE`]. Reduce Motion
/// keeps the dot still.
pub(crate) fn breathe(view: &NSView, on: bool) {
    let Some(layer) = view.layer() else { return };
    let key = NSString::from_str(BREATHE_KEY);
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
        anim.setToValue(Some(&NSNumber::new_f64(BREATHE_LOW)));
    }
    // Out and back makes one breath.
    anim.setDuration(motion::BREATHE / 2.0);
    anim.setAutoreverses(true);
    anim.setRepeatCount(f32::INFINITY);
    // A sine-like ease in and out, so the breath has no hard edges.
    let curve = CAMediaTimingFunction::functionWithControlPoints(0.37, 0.0, 0.63, 1.0);
    anim.setTimingFunction(Some(&curve));
    layer.addAnimation_forKey(&anim, Some(&key));
}

/// Fades `view` in, holds it for `hold` seconds, then fades it out, all on the
/// render server. The view's own alpha stays at zero, so it is gone once the
/// animation ends. Fades are already the Reduce Motion form: nothing moves.
/// Showing it again restarts the animation under the same `key`.
///
/// `view` must come from [`Surface::decoration`]. It keeps its frame at alpha
/// zero, and AppKit still sends clicks to a view it cannot see.
pub(crate) fn flash(view: &Surface, key: &str, hold: f64) {
    debug_assert!(
        view.is_passive(),
        "a flashed view must be a decoration, or it eats clicks once faded out"
    );
    let Some(layer) = view.layer() else {
        return;
    };
    view.setAlphaValue(0.0);
    let key = NSString::from_str(key);
    layer.removeAnimationForKey(&key);
    let fade = motion::FAST;
    let total = fade * 2.0 + hold;
    let anim = CAKeyframeAnimation::animationWithKeyPath(Some(&NSString::from_str("opacity")));
    let values: Vec<Retained<NSNumber>> = [0.0, 1.0, 1.0, 0.0]
        .into_iter()
        .map(NSNumber::new_f64)
        .collect();
    let times: Vec<Retained<NSNumber>> = [0.0, fade / total, 1.0 - fade / total, 1.0]
        .into_iter()
        .map(NSNumber::new_f64)
        .collect();
    // SAFETY: NSNumbers are valid values for an opacity animation. The cast
    // only forgets the element type, which setValues: does not name.
    unsafe {
        let values: Retained<NSArray> =
            Retained::cast_unchecked(NSArray::from_retained_slice(&values));
        anim.setValues(Some(&values));
    }
    anim.setKeyTimes(Some(&NSArray::from_retained_slice(&times)));
    anim.setDuration(total);
    layer.addAnimation_forKey(&anim, Some(&key));
}
