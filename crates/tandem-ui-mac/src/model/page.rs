//! The color a page shows before it first paints.
//!
//! A new browser fills its view with this color until the page draws. It matches the
//! page sheet behind the browser, so creating a tab, resizing or switching tabs never
//! shows Chromium's default white. Private windows use the same sheet: only their
//! paper is deeper.

use crate::tokens::Color;

/// The token behind web content: the page sheet and a browser before it paints.
pub const BACKGROUND: Color = Color::Sheet;

/// The page background for an appearance, as opaque `0xAARRGGBB` for CEF.
#[must_use]
pub const fn background_argb(dark: bool) -> u32 {
    BACKGROUND.pair().pick(dark).argb()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_is_the_sheet() {
        assert_eq!(BACKGROUND, Color::Sheet);
    }

    #[test]
    fn background_follows_appearance() {
        assert_eq!(background_argb(false), 0xFFFB_FAF6);
        assert_eq!(background_argb(true), 0xFF2B_2A26);
    }

    #[test]
    fn background_is_opaque_and_never_pure() {
        for dark in [false, true] {
            let argb = background_argb(dark);
            assert_eq!(argb >> 24, 0xFF, "CEF needs an opaque color");
            assert_ne!(argb, 0xFFFF_FFFF);
            assert_ne!(argb, 0xFF00_0000);
        }
    }
}
