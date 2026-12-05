//! Small views comment mode's cards share: word buttons, symbol buttons, wrapped
//! text and the card surface.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::{NSButton, NSLineBreakMode, NSTextField, NSView, NSWindowOrderingMode};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::mac::style::{color, font, label, symbol};
use crate::mac::views::{Fill, Outline, Surface};
use crate::tokens::{Color, Face, TypeStyle, Weight, radius, text};

/// A floating card: `sheet`, the one shadow, and a `rule` hairline edge, as Glance's.
pub(super) fn card(
    mtm: MainThreadMarker,
    root: &NSView,
    above: &NSView,
    corner: f64,
) -> Retained<Surface> {
    let host = Surface::new(mtm, Fill::Sheet, corner);
    host.set_shadow(true);
    host.set_outline(Some(Outline {
        color: Color::Rule,
        width: crate::tokens::HAIRLINE,
    }));
    host.setHidden(true);
    root.addSubview_positioned_relativeTo(&host, NSWindowOrderingMode::Below, Some(above));
    host
}

/// The card corner, for the list and the comment card.
pub(super) const CARD_RADIUS: f64 = radius::SHEET;

/// A borderless button with words, tinted `tone`.
pub(super) fn word_button(
    mtm: MainThreadMarker,
    title: &str,
    target: &AnyObject,
    action: Sel,
    tone: Color,
    style: TypeStyle,
) -> Retained<NSButton> {
    // SAFETY: the target implements the action, taking one object argument, and the
    // window's comment views keep it alive as long as the button.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            Some(target),
            Some(action),
            mtm,
        )
    };
    button.setBordered(false);
    button.setFont(Some(&font(mtm, style, Face::Ui)));
    button.setContentTintColor(Some(&color(tone)));
    button
}

/// A borderless button showing an SF Symbol, in `ink-2`, with a tooltip.
pub(super) fn symbol_button(
    mtm: MainThreadMarker,
    name: &str,
    tip: &str,
    target: &AnyObject,
    action: Sel,
) -> Retained<NSButton> {
    // SAFETY: as for `word_button`.
    let button = unsafe {
        match symbol(name, text::SMALL.size, Weight::Medium) {
            Some(image) => {
                NSButton::buttonWithImage_target_action(&image, Some(target), Some(action), mtm)
            }
            None => NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tip),
                Some(target),
                Some(action),
                mtm,
            ),
        }
    };
    button.setBordered(false);
    button.setContentTintColor(Some(&color(Color::Ink2)));
    button.setToolTip(Some(&NSString::from_str(tip)));
    button
}

/// A label that wraps onto `lines` lines at most, then ends in an ellipsis.
pub(super) fn wrapped(
    mtm: MainThreadMarker,
    words: &str,
    style: TypeStyle,
    face: Face,
    tone: Color,
    lines: isize,
) -> Retained<NSTextField> {
    let field = label(mtm, words, style, face, tone);
    field.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
    field.setMaximumNumberOfLines(lines);
    if let Some(cell) = field.cell() {
        cell.setWraps(true);
        cell.setTruncatesLastVisibleLine(true);
    }
    field
}

/// How tall `field` is at `width`.
pub(super) fn height_at(field: &NSTextField, width: f64) -> f64 {
    let bounds = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, 10_000.0));
    field
        .cell()
        .map_or(16.0, |cell| cell.cellSizeForBounds(bounds).height.ceil())
}
