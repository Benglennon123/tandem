//! The chrome's one-line text inputs: the command bar, find in page and the
//! closed tabs search. Built the same way so their placeholder and typed text
//! share one baseline.
//!
//! They do not use AppKit's single-line mode. A single-line cell places its
//! baseline by the system font of its control size, 13 pt at the regular
//! size, not by its own font. With Geist that draws the text, and so the
//! placeholder, `size - 13` pt too high, while the field editor lays typed
//! text out by the real font. So these cells stay multi-line, and
//! [`keep_one_line`] turns line breaks into spaces, as single-line mode would.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSFocusRingType, NSFont, NSTextField};
use objc2_foundation::{NSRect, NSString};

/// A borderless one-line input in `font`, showing `placeholder` when empty.
/// Its owner calls [`keep_one_line`] each time its text changes.
pub(crate) fn input_field(
    mtm: MainThreadMarker,
    font: &NSFont,
    placeholder: &str,
) -> Retained<NSTextField> {
    let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), NSRect::ZERO);
    field.setBezeled(false);
    field.setBordered(false);
    field.setDrawsBackground(false);
    field.setFocusRingType(NSFocusRingType::None);
    field.setFont(Some(font));
    field.setPlaceholderString(Some(&NSString::from_str(placeholder)));
    if let Some(cell) = field.cell() {
        cell.setScrollable(true);
        cell.setWraps(false);
    }
    field
}

/// Turns any line break the human pasted or typed into the field into a
/// space, leaving the caret where it was.
pub(crate) fn keep_one_line(field: &NSTextField) {
    let Some(editor) = field.currentEditor() else {
        return;
    };
    let Some(text) = one_line(&editor.string().to_string()) else {
        return;
    };
    let selection = editor.selectedRange();
    editor.setString(&NSString::from_str(&text));
    // Each break becomes one space, so the length and the selection hold.
    editor.setSelectedRange(selection);
}

/// `text` with each line break made a space, or `None` when it has none.
/// Every break replaced is one UTF-16 unit, and so is a space.
fn one_line(text: &str) -> Option<String> {
    let is_break = |c: char| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    text.contains(is_break).then(|| text.replace(is_break, " "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_without_breaks_is_left_alone() {
        assert_eq!(one_line("example.com"), None);
    }

    #[test]
    fn each_break_becomes_one_space() {
        assert_eq!(one_line("a\nb\r\nc").as_deref(), Some("a b  c"));
        assert_eq!(one_line("a\u{2028}b\u{2029}").as_deref(), Some("a b "));
    }

    #[test]
    fn length_in_utf16_holds() {
        let text = "é\r\n😀\n";
        let line = one_line(text).unwrap_or_default();
        assert_eq!(line.encode_utf16().count(), text.encode_utf16().count());
    }
}
