//! The color behind web content.
//!
//! The page sheet behind the browser follows the appearance. The canvas a browser
//! paints under a document is always the light `sheet`. A document that sets no
//! background of its own is a light document: its text is dark, so a dark canvas
//! would hide it. Pages that support dark mode declare `color-scheme` and Chromium
//! gives them a dark canvas itself. Private windows use the same sheet: only their
//! paper is deeper.

use crate::tokens::Color;

/// The token behind web content: the page sheet and the browser canvas.
pub const BACKGROUND: Color = Color::Sheet;

/// The browser canvas, as opaque `0xAARRGGBB` for CEF. Light in every appearance.
pub const CANVAS_ARGB: u32 = BACKGROUND.pair().pick(false).argb();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_is_the_sheet() {
        assert_eq!(BACKGROUND, Color::Sheet);
    }

    #[test]
    fn canvas_is_the_light_sheet() {
        assert_eq!(CANVAS_ARGB, 0xFFFB_FAF6);
    }

    #[test]
    fn canvas_is_opaque_and_never_pure() {
        assert_eq!(CANVAS_ARGB >> 24, 0xFF, "CEF needs an opaque color");
        assert_ne!(CANVAS_ARGB, 0xFFFF_FFFF);
    }
}
