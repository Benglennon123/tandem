//! The "Alpha" tag on the tool shelf. It says tandem is early and still
//! getting better. A private window puts "Private" in its place.

use super::*;

/// The tag's words.
const TEXT: &str = "Alpha";

/// What the tag says on hover.
const TIP: &str = "tandem is early. It gets faster and better with every update.";

/// Builds the "Alpha" tag inside `slot`, the tool shelf's tag slot.
pub(super) fn build(mtm: MainThreadMarker, slot: &NSView) {
    let pill = Surface::new(mtm, Fill::Tag, radius::CONTROL);
    let text = label(mtm, TEXT, text::CAPTION, Face::Ui, Color::Ink2);
    center_text(&text);
    let width = text_width(&text) + space::S8 * 2.0;
    pill.setFrame(ns_rect(Rect::new(0.0, 0.0, width, layout::BAR_TAG_HEIGHT)));
    place_label(&text, 0.0, width, layout::BAR_TAG_HEIGHT);
    pill.addSubview(&text);
    pill.setToolTip(Some(&NSString::from_str(TIP)));
    slot.addSubview(&pill);
}
