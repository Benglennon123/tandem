//! One key with its modifiers: how the menu spells it, how the human reads it,
//! and how the settings file stores it.

use super::{DELETE_KEY, DOWN_KEY, ESCAPE_KEY, Modifiers, TAB_KEY, UP_KEY};

/// The left arrow, as AppKit spells it in key equivalents.
pub const LEFT_KEY: &str = "\u{f702}";
/// The right arrow, as AppKit spells it in key equivalents.
pub const RIGHT_KEY: &str = "\u{f703}";
/// The Return key, as AppKit spells it in key equivalents.
pub const RETURN_KEY: &str = "\r";
/// The space bar.
pub const SPACE_KEY: &str = " ";
/// The forward delete key, as AppKit spells it in key equivalents.
pub const FORWARD_DELETE_KEY: &str = "\u{f728}";
/// F1, as AppKit spells it. F2 to F20 follow it.
const F1: u32 = 0xf704;
/// The highest function key AppKit names.
const F_LAST: u32 = 20;

/// Keys with a name in the settings file and a glyph on screen, besides
/// letters, digits, punctuation and function keys.
const NAMED: [(&str, &str, &str); 10] = [
    (TAB_KEY, "tab", "⇥"),
    (ESCAPE_KEY, "escape", "⎋"),
    (DELETE_KEY, "delete", "⌫"),
    (FORWARD_DELETE_KEY, "forward_delete", "⌦"),
    (RETURN_KEY, "return", "↩"),
    (SPACE_KEY, "space", "Space"),
    (UP_KEY, "up", "↑"),
    (DOWN_KEY, "down", "↓"),
    (LEFT_KEY, "left", "←"),
    (RIGHT_KEY, "right", "→"),
];

/// A key and the modifiers held with it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyBinding {
    /// Key equivalent, lowercase, as AppKit spells it.
    pub key: String,
    /// Modifiers held with the key.
    pub modifiers: Modifiers,
}

impl KeyBinding {
    /// A binding. The key is lowercased, since AppKit reads an uppercase key
    /// equivalent as needing Shift.
    #[must_use]
    pub fn new(key: &str, modifiers: Modifiers) -> Self {
        Self {
            key: key.to_lowercase(),
            modifiers,
        }
    }

    /// The binding for a key press, from the characters the key types with no
    /// modifiers. `None` for a press that types nothing a menu can hold, such as
    /// a modifier alone.
    #[must_use]
    pub fn from_press(characters: &str, modifiers: Modifiers) -> Option<Self> {
        let key = match characters {
            // The keyboard's delete key types DEL. Menus spell it backspace.
            "\u{7f}" => DELETE_KEY,
            // The keypad's Enter.
            "\u{3}" => RETURN_KEY,
            // Shift Tab types back tab.
            "\u{19}" => TAB_KEY,
            "" => return None,
            other => other,
        };
        let mut chars = key.chars();
        let one = chars.next().filter(|_| chars.next().is_none())?;
        let known = NAMED.iter().any(|(k, _, _)| *k == key) || function_number(one).is_some();
        if !known && (one.is_control() || ('\u{f700}'..='\u{f8ff}').contains(&one)) {
            return None;
        }
        Some(Self::new(key, modifiers))
    }

    /// True for `key` with `modifiers`, in any case.
    #[must_use]
    pub fn matches(&self, key: &str, modifiers: Modifiers) -> bool {
        self.modifiers == modifiers && self.key.eq_ignore_ascii_case(key)
    }

    /// As the menu shows it, such as "⇧⌘C".
    #[must_use]
    pub fn label(&self) -> String {
        let Modifiers {
            command,
            shift,
            control,
            option,
        } = self.modifiers;
        let mut out = String::new();
        for (held, glyph) in [(control, '⌃'), (option, '⌥'), (shift, '⇧'), (command, '⌘')] {
            if held {
                out.push(glyph);
            }
        }
        if let Some((_, _, glyph)) = NAMED.iter().find(|(k, _, _)| *k == self.key) {
            out.push_str(glyph);
        } else if let Some(n) = self.key.chars().next().and_then(function_number) {
            out.push_str(&format!("F{n}"));
        } else {
            out.push_str(&self.key.to_uppercase());
        }
        out
    }

    /// As the settings file stores it, such as `cmd+shift+c`.
    #[must_use]
    pub fn to_spec(&self) -> String {
        let m = self.modifiers;
        let mut parts: Vec<String> = [
            (m.command, "cmd"),
            (m.control, "ctrl"),
            (m.option, "option"),
            (m.shift, "shift"),
        ]
        .into_iter()
        .filter(|(held, _)| *held)
        .map(|(_, name)| name.to_owned())
        .collect();
        let key = if let Some((_, name, _)) = NAMED.iter().find(|(k, _, _)| *k == self.key) {
            (*name).to_owned()
        } else if let Some(n) = self.key.chars().next().and_then(function_number) {
            format!("f{n}")
        } else if self.key == "+" {
            "plus".to_owned()
        } else {
            self.key.clone()
        };
        parts.push(key);
        parts.join("+")
    }

    /// Reads a binding written by [`KeyBinding::to_spec`]. `None` when it is not one.
    #[must_use]
    pub fn from_spec(spec: &str) -> Option<Self> {
        let mut parts: Vec<&str> = spec.split('+').collect();
        let key = parts.pop()?;
        let mut modifiers = Modifiers::NONE;
        for part in parts {
            let flag = match part {
                "cmd" => &mut modifiers.command,
                "shift" => &mut modifiers.shift,
                "ctrl" => &mut modifiers.control,
                "option" => &mut modifiers.option,
                _ => return None,
            };
            if *flag {
                return None;
            }
            *flag = true;
        }
        let key = if let Some((k, _, _)) = NAMED.iter().find(|(_, name, _)| *name == key) {
            (*k).to_owned()
        } else if key == "plus" {
            "+".to_owned()
        } else if let Some(n) = key
            .strip_prefix('f')
            .and_then(|n| n.parse::<u32>().ok())
            .filter(|n| (1..=F_LAST).contains(n))
        {
            char::from_u32(F1 + n - 1)?.to_string()
        } else {
            let mut chars = key.chars();
            let one = chars.next().filter(|_| chars.next().is_none())?;
            if one.is_control() || one.is_whitespace() || one.is_uppercase() {
                return None;
            }
            key.to_owned()
        };
        Some(Self { key, modifiers })
    }
}

/// The number of a function key, 1 for F1.
fn function_number(c: char) -> Option<u32> {
    let n = u32::from(c).checked_sub(F1)? + 1;
    (n <= F_LAST).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_read_like_the_menu() {
        let b = |k, m| KeyBinding::new(k, m).label();
        assert_eq!(b("c", Modifiers::CMD_SHIFT), "⇧⌘C");
        assert_eq!(b(TAB_KEY, Modifiers::CTRL), "⌃⇥");
        assert_eq!(b(ESCAPE_KEY, Modifiers::NONE), "⎋");
        assert_eq!(b(DELETE_KEY, Modifiers::CMD_SHIFT), "⇧⌘⌫");
        assert_eq!(b(DOWN_KEY, Modifiers::CMD_OPTION), "⌥⌘↓");
        assert_eq!(b(SPACE_KEY, Modifiers::CTRL), "⌃Space");
        assert_eq!(b("\u{f705}", Modifiers::CMD), "⌘F2");
        assert_eq!(b("[", Modifiers::CMD), "⌘[");
    }

    #[test]
    fn specs_round_trip() {
        let all = [
            KeyBinding::new("t", Modifiers::CMD),
            KeyBinding::new("p", Modifiers::CMD_SHIFT),
            KeyBinding::new("+", Modifiers::CMD),
            KeyBinding::new("=", Modifiers::CMD),
            KeyBinding::new(TAB_KEY, Modifiers::CTRL_SHIFT),
            KeyBinding::new(UP_KEY, Modifiers::CMD_OPTION),
            KeyBinding::new(ESCAPE_KEY, Modifiers::NONE),
            KeyBinding::new("\u{f70f}", Modifiers::CTRL),
            KeyBinding::new("\\", Modifiers::CMD_OPTION),
        ];
        for b in all {
            let spec = b.to_spec();
            assert_eq!(KeyBinding::from_spec(&spec), Some(b.clone()), "{spec}");
        }
        assert_eq!(
            KeyBinding::new("p", Modifiers::CMD_SHIFT).to_spec(),
            "cmd+shift+p"
        );
        assert_eq!(KeyBinding::new("+", Modifiers::CMD).to_spec(), "cmd+plus");
    }

    #[test]
    fn bad_specs_read_as_nothing() {
        for spec in [
            "",
            "cmd+",
            "hyper+t",
            "cmd+cmd+t",
            "cmd+ab",
            "cmd+T",
            "f99",
            "cmd+\u{1}",
        ] {
            assert_eq!(KeyBinding::from_spec(spec), None, "{spec:?}");
        }
    }

    #[test]
    fn presses_become_menu_keys() {
        let p = |c| KeyBinding::from_press(c, Modifiers::CMD).map(|b| b.key);
        assert_eq!(p("T").as_deref(), Some("t"));
        assert_eq!(p("\u{7f}").as_deref(), Some(DELETE_KEY));
        assert_eq!(p("\u{3}").as_deref(), Some(RETURN_KEY));
        assert_eq!(p("\u{19}").as_deref(), Some(TAB_KEY));
        assert_eq!(p(UP_KEY).as_deref(), Some(UP_KEY));
        assert_eq!(p("\u{f704}").as_deref(), Some("\u{f704}"));
        assert_eq!(p(""), None);
        assert_eq!(p("ab"), None);
        assert_eq!(p("\u{1}"), None);
        // Home has no name here, so it cannot be bound.
        assert_eq!(p("\u{f729}"), None);
    }

    #[test]
    fn matching_ignores_case() {
        let b = KeyBinding::new("g", Modifiers::CMD_SHIFT);
        assert!(b.matches("G", Modifiers::CMD_SHIFT));
        assert!(!b.matches("g", Modifiers::CMD));
    }
}
