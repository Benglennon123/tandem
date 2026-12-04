//! The name of the space you are in, in the sidebar's bottom bar.
//!
//! It sits just before the space dots, so the dots read as places and the tab
//! list starts with your tabs, not a heading. Double-click it to rename the
//! space. Its menu is the space's menu.

use super::*;

/// Builds the name label, empty until the first layout.
pub(super) fn build(mtm: MainThreadMarker, parent: &NSView) -> Retained<NSTextField> {
    let style = TypeStyle {
        weight: Weight::Medium,
        ..text::SMALL
    };
    // The space you are in is never a hint, so it stays in ink.
    let name = label(mtm, "", style, Face::Ui, Color::Ink);
    name.setAlignment(objc2_app_kit::NSTextAlignment::Right);
    parent.addSubview(&name);
    name
}

impl State {
    /// Shows the active space's name and places it before the dots.
    pub(super) fn place_space_name(&self, width: f64, height: f64) {
        let name = &self.ui.space_name;
        set_text(name, self.browser.active_space().name());
        let mut frame = self.space_name_frame(width, height);
        // Centred on the dots, not hung from the top of the bar's slot.
        let h = name.intrinsicContentSize().height.ceil();
        frame.y += ((frame.height - h) / 2.0).round();
        frame.height = h;
        name.setFrame(ns_rect(frame));
    }

    /// Where the name sits, for its frame and its clicks.
    pub(super) fn space_name_frame(&self, width: f64, height: f64) -> Rect {
        let text = text_width(&self.ui.space_name);
        layout::space_name_frame(width, height, self.browser.spaces().len(), text)
    }

    /// True when a point in the sidebar is on the name.
    pub(super) fn space_name_hit(&self, x: f64, y: f64) -> bool {
        let (width, height) = self.sidebar_size();
        !self.on_top() && self.space_name_frame(width, height).contains(x, y)
    }
}
