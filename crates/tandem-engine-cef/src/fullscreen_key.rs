//! Which key leaves HTML fullscreen. Chrome's browser layer exits fullscreen on
//! Esc, but an embedded Alloy browser has no such layer, so the keyboard handler
//! in `embed/keyboard.rs` asks this module and exits fullscreen itself.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

/// Windows virtual key code for Esc, which CEF reports on every platform.
const VKEY_ESCAPE: i32 = 0x1B;

/// CEF event flags for Shift, Control, Option and Command.
const HELD_MODIFIERS: u32 = (1 << 1) | (1 << 2) | (1 << 3) | (1 << 7);

/// A key press as CEF reports it before the page sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KeyPress {
    /// True for the raw key down, the first event of a press.
    pub key_down: bool,
    /// The Windows virtual key code.
    pub code: i32,
    /// CEF event flags.
    pub modifiers: u32,
}

/// True if `key` should take a page in HTML fullscreen out of it: a plain Esc.
pub(crate) fn leaves_fullscreen(key: KeyPress, fullscreen: bool) -> bool {
    fullscreen && key.key_down && key.code == VKEY_ESCAPE && key.modifiers & HELD_MODIFIERS == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn esc(modifiers: u32) -> KeyPress {
        KeyPress {
            key_down: true,
            code: VKEY_ESCAPE,
            modifiers,
        }
    }

    #[test]
    fn plain_esc_leaves_fullscreen() {
        assert!(leaves_fullscreen(esc(0), true));
    }

    #[test]
    fn caps_lock_does_not_matter() {
        assert!(leaves_fullscreen(esc(1), true));
    }

    #[test]
    fn esc_outside_fullscreen_goes_to_the_page() {
        assert!(!leaves_fullscreen(esc(0), false));
    }

    #[test]
    fn esc_with_a_modifier_goes_to_the_page() {
        for flag in [1 << 1, 1 << 2, 1 << 3, 1 << 7] {
            assert!(!leaves_fullscreen(esc(flag), true), "flag {flag}");
        }
    }

    #[test]
    fn only_the_key_down_counts() {
        let up = KeyPress {
            key_down: false,
            ..esc(0)
        };
        assert!(!leaves_fullscreen(up, true));
    }

    #[test]
    fn other_keys_go_to_the_page() {
        let f = KeyPress {
            code: 0x46,
            ..esc(0)
        };
        assert!(!leaves_fullscreen(f, true));
    }
}
