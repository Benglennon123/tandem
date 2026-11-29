//! The key name table: what `Input.dispatchKeyEvent` needs for each key on a US layout.
//!
//! A key is named the way the DOM names it (`Enter`, `ArrowDown`, `a`, `A`, `1`, `/`),
//! by its DOM `code` (`KeyA`, `Digit1`, `Slash`), or by a few common aliases (`Esc`,
//! `Return`, `Up`, `Space`). Named keys match without regard to case.

/// One key, as Chromium's key events describe it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Key {
    /// The DOM `key` value, such as `Enter` or `a`.
    pub(crate) key: &'static str,
    /// The DOM `code` value, the physical key, such as `KeyA`.
    pub(crate) code: &'static str,
    /// The Windows virtual key code Chromium reads, such as 13 for Enter.
    pub(crate) key_code: u16,
    /// The text the key types, if any.
    pub(crate) text: Option<&'static str>,
    /// True when typing this key needs Shift on a US layout, as for `A` or `?`.
    pub(crate) shifted: bool,
    /// 0 for most keys, 1 for the left modifier keys.
    pub(crate) location: u8,
}

/// A modifier key, with the bit Chromium uses for it in `modifiers`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Modifier {
    /// Alt, or Option on a Mac keyboard.
    Alt,
    /// Control.
    Control,
    /// Meta, or Command on a Mac keyboard.
    Meta,
    /// Shift.
    Shift,
}

impl Modifier {
    /// The bit in `Input.dispatchKeyEvent`'s `modifiers`.
    #[must_use]
    pub(crate) fn bit(self) -> u8 {
        match self {
            Self::Alt => 1,
            Self::Control => 2,
            Self::Meta => 4,
            Self::Shift => 8,
        }
    }

    /// The modifier's own key, pressed before the main key.
    #[must_use]
    pub(crate) fn key(self) -> Key {
        let (key, code, key_code) = match self {
            Self::Alt => ("Alt", "AltLeft", 18),
            Self::Control => ("Control", "ControlLeft", 17),
            Self::Meta => ("Meta", "MetaLeft", 91),
            Self::Shift => ("Shift", "ShiftLeft", 16),
        };
        Key {
            key,
            code,
            key_code,
            text: None,
            shifted: false,
            location: 1,
        }
    }

    /// Reads a modifier name. `ControlOrMeta` and `Cmd` mean Meta, since tandem runs on macOS.
    #[must_use]
    pub(crate) fn parse(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "alt" | "option" | "opt" => Some(Self::Alt),
            "control" | "ctrl" => Some(Self::Control),
            "meta" | "cmd" | "command" | "controlormeta" => Some(Self::Meta),
            "shift" => Some(Self::Shift),
            _ => None,
        }
    }
}

/// Keys that type no text, or a fixed text, by DOM key name.
const NAMED: &[(&str, &str, u16, Option<&str>)] = &[
    ("Enter", "Enter", 13, Some("\r")),
    ("Tab", "Tab", 9, None),
    ("Escape", "Escape", 27, None),
    ("Backspace", "Backspace", 8, None),
    ("Delete", "Delete", 46, None),
    ("Insert", "Insert", 45, None),
    (" ", "Space", 32, Some(" ")),
    ("ArrowUp", "ArrowUp", 38, None),
    ("ArrowDown", "ArrowDown", 40, None),
    ("ArrowLeft", "ArrowLeft", 37, None),
    ("ArrowRight", "ArrowRight", 39, None),
    ("Home", "Home", 36, None),
    ("End", "End", 35, None),
    ("PageUp", "PageUp", 33, None),
    ("PageDown", "PageDown", 34, None),
    ("F1", "F1", 112, None),
    ("F2", "F2", 113, None),
    ("F3", "F3", 114, None),
    ("F4", "F4", 115, None),
    ("F5", "F5", 116, None),
    ("F6", "F6", 117, None),
    ("F7", "F7", 118, None),
    ("F8", "F8", 119, None),
    ("F9", "F9", 120, None),
    ("F10", "F10", 121, None),
    ("F11", "F11", 122, None),
    ("F12", "F12", 123, None),
];

/// Other names agents use for named keys.
const ALIASES: &[(&str, &str)] = &[
    ("esc", "Escape"),
    ("return", "Enter"),
    ("del", "Delete"),
    ("space", " "),
    ("spacebar", " "),
    ("up", "ArrowUp"),
    ("down", "ArrowDown"),
    ("left", "ArrowLeft"),
    ("right", "ArrowRight"),
    ("pgup", "PageUp"),
    ("pgdn", "PageDown"),
];

/// US layout punctuation: the unshifted and shifted character, the code and the key code.
const PUNCTUATION: &[(&str, &str, &str, u16)] = &[
    ("-", "_", "Minus", 189),
    ("=", "+", "Equal", 187),
    ("[", "{", "BracketLeft", 219),
    ("]", "}", "BracketRight", 221),
    ("\\", "|", "Backslash", 220),
    (";", ":", "Semicolon", 186),
    ("'", "\"", "Quote", 222),
    (",", "<", "Comma", 188),
    (".", ">", "Period", 190),
    ("/", "?", "Slash", 191),
    ("`", "~", "Backquote", 192),
];

/// US layout digits: the digit and the character Shift gives it.
const DIGITS: &[(&str, &str)] = &[
    ("0", ")"),
    ("1", "!"),
    ("2", "@"),
    ("3", "#"),
    ("4", "$"),
    ("5", "%"),
    ("6", "^"),
    ("7", "&"),
    ("8", "*"),
    ("9", "("),
];

const LOWER: [&str; 26] = [
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s",
    "t", "u", "v", "w", "x", "y", "z",
];
const UPPER: [&str; 26] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S",
    "T", "U", "V", "W", "X", "Y", "Z",
];
const LETTER_CODES: [&str; 26] = [
    "KeyA", "KeyB", "KeyC", "KeyD", "KeyE", "KeyF", "KeyG", "KeyH", "KeyI", "KeyJ", "KeyK", "KeyL",
    "KeyM", "KeyN", "KeyO", "KeyP", "KeyQ", "KeyR", "KeyS", "KeyT", "KeyU", "KeyV", "KeyW", "KeyX",
    "KeyY", "KeyZ",
];
const DIGIT_CODES: [&str; 10] = [
    "Digit0", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8",
    "Digit9",
];

impl Key {
    /// Looks up a key by DOM key name, DOM code or alias. `None` if tandem doesn't know it.
    #[must_use]
    pub(crate) fn parse(name: &str) -> Option<Self> {
        if name.is_empty() {
            return None;
        }
        let lower = name.to_ascii_lowercase();
        let name = ALIASES
            .iter()
            .find(|(alias, _)| *alias == lower)
            .map_or(name, |(_, key)| key);
        named(name)
            .or_else(|| letter(name))
            .or_else(|| digit(name))
            .or_else(|| punctuation(name))
    }

    /// The same key with Shift held, as `A` for `a` or `?` for `/`. Keys whose text
    /// Shift doesn't change come back as they are.
    #[must_use]
    pub(crate) fn with_shift(self) -> Self {
        if self.shifted {
            return self;
        }
        let shifted = match self.text {
            Some(text) => letter_index(text)
                .map(|i| UPPER[i])
                .or_else(|| DIGITS.iter().find(|(d, _)| *d == text).map(|(_, s)| *s))
                .or_else(|| {
                    PUNCTUATION
                        .iter()
                        .find(|(u, _, _, _)| *u == text)
                        .map(|(_, s, _, _)| *s)
                }),
            None => None,
        };
        shifted.and_then(Self::parse).unwrap_or(self)
    }

    /// The same key without Shift, as `a` for `A`. Used for `unmodifiedText`.
    #[must_use]
    pub(crate) fn unshifted_text(&self) -> Option<&'static str> {
        let text = self.text?;
        if !self.shifted {
            return Some(text);
        }
        letter_index(text)
            .map(|i| LOWER[i])
            .or_else(|| DIGITS.iter().find(|(_, s)| *s == text).map(|(d, _)| *d))
            .or_else(|| {
                PUNCTUATION
                    .iter()
                    .find(|(_, s, _, _)| *s == text)
                    .map(|(u, _, _, _)| *u)
            })
    }
}

fn plain(key: &'static str, code: &'static str, key_code: u16, text: Option<&'static str>) -> Key {
    Key {
        key,
        code,
        key_code,
        text,
        shifted: false,
        location: 0,
    }
}

fn named(name: &str) -> Option<Key> {
    NAMED
        .iter()
        .find(|(key, code, _, _)| key.eq_ignore_ascii_case(name) || code.eq_ignore_ascii_case(name))
        .map(|&(key, code, key_code, text)| plain(key, code, key_code, text))
}

fn letter_index(name: &str) -> Option<usize> {
    LOWER
        .iter()
        .position(|l| *l == name)
        .or_else(|| UPPER.iter().position(|u| *u == name))
}

fn letter(name: &str) -> Option<Key> {
    let (i, shifted) = if let Some(i) = LOWER.iter().position(|l| *l == name) {
        (i, false)
    } else if let Some(i) = UPPER.iter().position(|u| *u == name) {
        (i, true)
    } else {
        let i = LETTER_CODES
            .iter()
            .position(|c| c.eq_ignore_ascii_case(name))?;
        (i, false)
    };
    let key = if shifted { UPPER[i] } else { LOWER[i] };
    Some(Key {
        key,
        code: LETTER_CODES[i],
        // `A` is 65. The table has 26 entries, so this never overflows.
        key_code: 65 + u16::try_from(i).unwrap_or(0),
        text: Some(key),
        shifted,
        location: 0,
    })
}

fn digit(name: &str) -> Option<Key> {
    let (i, shifted) = if let Some(i) = DIGITS.iter().position(|(d, _)| *d == name) {
        (i, false)
    } else if let Some(i) = DIGITS.iter().position(|(_, s)| *s == name) {
        (i, true)
    } else {
        let i = DIGIT_CODES
            .iter()
            .position(|c| c.eq_ignore_ascii_case(name))?;
        (i, false)
    };
    let key = if shifted { DIGITS[i].1 } else { DIGITS[i].0 };
    Some(Key {
        key,
        code: DIGIT_CODES[i],
        key_code: 48 + u16::try_from(i).unwrap_or(0),
        text: Some(key),
        shifted,
        location: 0,
    })
}

fn punctuation(name: &str) -> Option<Key> {
    PUNCTUATION
        .iter()
        .find_map(|&(plain_char, shift_char, code, key_code)| {
            let shifted = if name == plain_char || name.eq_ignore_ascii_case(code) {
                false
            } else if name == shift_char {
                true
            } else {
                return None;
            };
            let key = if shifted { shift_char } else { plain_char };
            Some(Key {
                key,
                code,
                key_code,
                text: Some(key),
                shifted,
                location: 0,
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> Key {
        Key::parse(name).unwrap_or_else(|| panic!("no key {name}"))
    }

    #[test]
    fn named_keys_carry_chromium_codes() {
        let enter = key("Enter");
        assert_eq!(
            (enter.code, enter.key_code, enter.text),
            ("Enter", 13, Some("\r"))
        );
        let down = key("ArrowDown");
        assert_eq!(
            (down.code, down.key_code, down.text),
            ("ArrowDown", 40, None)
        );
        assert_eq!(key("Escape").key_code, 27);
        assert_eq!(key("Tab").key_code, 9);
        assert_eq!(key("F5").key_code, 116);
    }

    #[test]
    fn names_match_without_case_and_through_aliases() {
        assert_eq!(key("enter"), key("Enter"));
        assert_eq!(key("Esc"), key("Escape"));
        assert_eq!(key("return"), key("Enter"));
        assert_eq!(key("Space"), key(" "));
        assert_eq!(key("Up"), key("ArrowUp"));
        assert_eq!(key("pagedown"), key("PageDown"));
    }

    #[test]
    fn letters_keep_case_and_share_a_code() {
        let a = key("a");
        assert_eq!(
            (a.code, a.key_code, a.text, a.shifted),
            ("KeyA", 65, Some("a"), false)
        );
        let big = key("A");
        assert_eq!(
            (big.code, big.key_code, big.text, big.shifted),
            ("KeyA", 65, Some("A"), true)
        );
        assert_eq!(big.unshifted_text(), Some("a"));
        assert_eq!(key("KeyZ").key_code, 90);
    }

    #[test]
    fn digits_and_punctuation_follow_the_us_layout() {
        assert_eq!(key("7").code, "Digit7");
        assert_eq!(key("7").key_code, 55);
        let bang = key("!");
        assert_eq!(
            (bang.code, bang.shifted, bang.unshifted_text()),
            ("Digit1", true, Some("1"))
        );
        let q = key("?");
        assert_eq!(
            (q.code, q.key_code, q.unshifted_text()),
            ("Slash", 191, Some("/"))
        );
        assert_eq!(key("Slash").text, Some("/"));
    }

    #[test]
    fn shift_gives_the_us_layout_character() {
        assert_eq!(key("a").with_shift(), key("A"));
        assert_eq!(key("1").with_shift(), key("!"));
        assert_eq!(key("/").with_shift(), key("?"));
        assert_eq!(key("A").with_shift(), key("A"));
        assert_eq!(key("Enter").with_shift(), key("Enter"));
    }

    #[test]
    fn unknown_names_are_refused() {
        assert_eq!(Key::parse(""), None);
        assert_eq!(Key::parse("Hyper"), None);
        assert_eq!(Key::parse("é"), None);
    }

    #[test]
    fn modifiers_read_mac_and_pc_names() {
        assert_eq!(Modifier::parse("Ctrl"), Some(Modifier::Control));
        assert_eq!(Modifier::parse("Cmd"), Some(Modifier::Meta));
        assert_eq!(Modifier::parse("ControlOrMeta"), Some(Modifier::Meta));
        assert_eq!(Modifier::parse("Option"), Some(Modifier::Alt));
        assert_eq!(Modifier::Shift.key().key_code, 16);
        assert_eq!(Modifier::parse("a"), None);
    }
}
