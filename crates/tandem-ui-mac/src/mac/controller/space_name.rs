//! The name of the space you are in, in the sidebar's space row.
//!
//! It starts the row as a tab's title would, with the space dots at the row's
//! right end, so the dots read as places and the tab list starts with your
//! tabs, not a heading. Double-click it to rename the
//! space. Its menu is the space's menu.

use super::*;

/// Builds the name label, empty until the first layout.
pub(super) fn build(mtm: MainThreadMarker, parent: &NSView) -> Retained<NSTextField> {
    let style = TypeStyle {
        weight: Weight::Medium,
        ..text::BODY
    };
    // The space you are in is never a hint, so it stays in ink.
    let name = label(mtm, "", style, Face::Ui, Color::Ink);
    parent.addSubview(&name);
    name
}

impl State {
    /// Shows the active space's name and places it on the space row.
    pub(super) fn place_space_name(&self, foot: &layout::Foot) {
        let name = &self.ui.space_name;
        set_text(name, self.browser.active_space().name());
        let mut frame = foot.space_name(text_width(name));
        // Centred on the row, not hung from the top of its slot.
        let h = name.intrinsicContentSize().height.ceil();
        frame.y += ((frame.height - h) / 2.0).round();
        frame.height = h;
        name.setFrame(ns_rect(frame));
    }

    /// True when a point in the sidebar is on the name.
    pub(super) fn space_name_hit(&self, x: f64, y: f64) -> bool {
        if self.on_top() {
            return false;
        }
        let foot = self.foot();
        foot.space_name(text_width(&self.ui.space_name))
            .contains(x, y)
    }
}
