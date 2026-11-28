//! Rows shared by the appearance and tabs sections: a name on the left and a
//! pop-up menu or checkbox on the right.

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSButton, NSControlStateValueOff, NSControlStateValueOn, NSPopUpButton, NSTextField,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use tandem_settings::{Choice, index_of};

use super::{BODY_WIDTH, CONTROL_HEIGHT, Cx, Flipped, place_text};
use crate::mac::style::font;
use crate::tokens::{Color, Face, space, text};

/// Width of a pop-up menu.
pub(super) const MENU_WIDTH: f64 = 200.0;
/// Height of one row, with the gap below it.
pub(super) const ROW_STEP: f64 = CONTROL_HEIGHT + space::S8;

/// Adds a name at `y`, left aligned, beside a control on the right.
fn name(cx: &Cx, view: &Flipped, title: &str, y: f64) {
    let label = cx.label(title, text::BODY, Color::Ink);
    label.setFrame(NSRect::new(
        NSPoint::new(0.0, y + space::S4),
        NSSize::new(BODY_WIDTH - MENU_WIDTH - space::S16, text::BODY.line),
    ));
    view.addSubview(&label);
}

/// A named pop-up menu of every option of `T`, at `y`. `pick` runs with the chosen
/// option.
pub(super) fn menu<T: Choice>(
    cx: &Cx,
    view: &Flipped,
    title: &str,
    y: f64,
    pick: impl Fn(T) + 'static,
) -> Retained<NSPopUpButton> {
    let mtm = cx.mtm;
    let frame = NSRect::new(
        NSPoint::new(BODY_WIDTH - MENU_WIDTH, y),
        NSSize::new(MENU_WIDTH, CONTROL_HEIGHT),
    );
    let popup = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), frame, false);
    popup.setFont(Some(&font(mtm, text::BODY, Face::Ui)));
    for option in T::ALL {
        popup.addItemWithTitle(&NSString::from_str(option.label()));
    }
    name(cx, view, title, y);
    view.addSubview(&popup);
    let weak = popup.clone();
    cx.on_action(&popup, move || {
        let index = usize::try_from(weak.indexOfSelectedItem()).unwrap_or(0);
        if let Some(option) = T::ALL.get(index) {
            pick(*option);
        }
    });
    popup
}

/// Selects `value` in a menu built by [`menu`].
pub(super) fn select<T: Choice>(popup: &NSPopUpButton, value: T) {
    popup.selectItemAtIndex(isize::try_from(index_of(value)).unwrap_or_default());
}

/// A checkbox at `y`, the full body wide. `toggle` runs with its new state.
pub(super) fn checkbox(
    cx: &Cx,
    view: &Flipped,
    title: &str,
    y: f64,
    toggle: impl Fn(bool) + 'static,
) -> Retained<NSButton> {
    // SAFETY: no target or action yet. `on_action` sets both.
    let button = unsafe {
        NSButton::checkboxWithTitle_target_action(&NSString::from_str(title), None, None, cx.mtm)
    };
    button.setFont(Some(&font(cx.mtm, text::BODY, Face::Ui)));
    button.setFrame(NSRect::new(
        NSPoint::new(0.0, y),
        NSSize::new(BODY_WIDTH, CONTROL_HEIGHT),
    ));
    view.addSubview(&button);
    let weak = button.clone();
    cx.on_action(&button, move || {
        toggle(weak.state() == NSControlStateValueOn)
    });
    button
}

/// A small wrapped note at `y`, tucked under the row above. Returns the height
/// it adds.
pub(super) fn hint(cx: &Cx, view: &Flipped, s: &str, y: f64) -> f64 {
    let field: Retained<NSTextField> = cx.paragraph(s, text::SMALL, Color::Ink2);
    view.addSubview(&field);
    place_text(&field, 0.0, y - space::S4, BODY_WIDTH) - space::S4
}

/// Ticks or clears a checkbox.
pub(super) fn set_checked(button: &NSButton, on: bool) {
    button.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
}
