//! Chords such as `Control+Shift+A`, and the `Input.dispatchKeyEvent` calls that press one.

use serde_json::{Value, json};

use super::keys::{Key, Modifier};

/// One key with the modifiers held while it is pressed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chord {
    /// Modifiers, in the order they were named.
    pub modifiers: Vec<Modifier>,
    /// The key itself, already shifted when Shift is held.
    pub key: Key,
}

/// Why a key name could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChordError {
    /// Nothing was given.
    #[error("press_key needs a key, such as Enter or Control+A")]
    Empty,
    /// The key or a modifier has no entry in the key table.
    #[error("unknown key {0:?}. Use DOM key names such as Enter, Escape, ArrowDown, a or F5")]
    UnknownKey(String),
    /// Only modifiers were named, or a modifier came last.
    #[error("{0:?} has no key after its modifiers, as in Control+A")]
    NoKey(String),
}

impl Chord {
    /// Reads `Enter`, `a`, `Shift+Tab` or `Control+Shift+Z`. A literal plus is `+`
    /// on its own or after a modifier, as in `Shift++`.
    ///
    /// # Errors
    ///
    /// A [`ChordError`] that says what a valid key looks like.
    pub fn parse(text: &str) -> Result<Self, ChordError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(ChordError::Empty);
        }
        let (mods, key_name) = split(text);
        let mut modifiers = Vec::new();
        for name in mods {
            let m = Modifier::parse(name).ok_or_else(|| ChordError::UnknownKey(name.into()))?;
            if !modifiers.contains(&m) {
                modifiers.push(m);
            }
        }
        if key_name.is_empty() || Modifier::parse(key_name).is_some() && !modifiers.is_empty() {
            return Err(ChordError::NoKey(text.into()));
        }
        let key = match Modifier::parse(key_name) {
            Some(m) => m.key(),
            None => Key::parse(key_name).ok_or_else(|| ChordError::UnknownKey(key_name.into()))?,
        };
        let key = if modifiers.contains(&Modifier::Shift) {
            key.with_shift()
        } else {
            key
        };
        Ok(Self { modifiers, key })
    }

    /// The `modifiers` bit mask for the main key.
    #[must_use]
    pub fn mask(&self) -> u8 {
        self.modifiers.iter().fold(0, |m, k| m | k.bit())
    }

    /// Whether Control, Meta or Alt is held, so the key types no text.
    fn is_shortcut(&self) -> bool {
        self.modifiers
            .iter()
            .any(|m| matches!(m, Modifier::Control | Modifier::Meta | Modifier::Alt))
    }

    /// The editing command macOS would run for this chord. Synthetic key events on
    /// macOS don't go through the system's key bindings, so Chromium needs it named.
    /// Control works like Command here, since agents write either for select all.
    fn command(&self) -> Option<&'static str> {
        let held = |m| self.modifiers.contains(&m);
        if held(Modifier::Alt) || !(held(Modifier::Meta) || held(Modifier::Control)) {
            return None;
        }
        let shift = held(Modifier::Shift);
        match (self.key.code, shift) {
            ("KeyA", false) => Some("selectAll"),
            ("KeyC", false) => Some("copy"),
            ("KeyX", false) => Some("cut"),
            ("KeyV", false) => Some("paste"),
            ("KeyZ", false) => Some("undo"),
            ("KeyZ", true) => Some("redo"),
            _ => None,
        }
    }

    /// The `Input.dispatchKeyEvent` parameters that press and release this chord:
    /// each modifier down, the key down and up, then the modifiers up in reverse.
    #[must_use]
    pub fn events(&self) -> Vec<Value> {
        let mut events = Vec::with_capacity(2 + 2 * self.modifiers.len());
        let mut held = 0u8;
        for m in &self.modifiers {
            held |= m.bit();
            events.push(event("rawKeyDown", &m.key(), held, None, None));
        }
        let text = if self.is_shortcut() {
            None
        } else {
            self.key.text
        };
        let down = if text.is_some() {
            "keyDown"
        } else {
            "rawKeyDown"
        };
        events.push(event(down, &self.key, held, text, self.command()));
        events.push(event("keyUp", &self.key, held, None, None));
        for m in self.modifiers.iter().rev() {
            held &= !m.bit();
            events.push(event("keyUp", &m.key(), held, None, None));
        }
        events
    }
}

/// Splits `Control+Shift++` into `["Control", "Shift"]` and `+`.
fn split(text: &str) -> (Vec<&str>, &str) {
    if text == "+" {
        return (Vec::new(), "+");
    }
    if let Some(head) = text.strip_suffix("++") {
        return (head.split('+').collect(), "+");
    }
    let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
    let key = parts.pop().unwrap_or_default();
    (parts, key)
}

fn event(kind: &str, key: &Key, modifiers: u8, text: Option<&str>, command: Option<&str>) -> Value {
    let mut e = json!({
        "type": kind,
        "modifiers": modifiers,
        "key": key.key,
        "code": key.code,
        "windowsVirtualKeyCode": key.key_code,
        "nativeVirtualKeyCode": key.key_code,
        "location": key.location,
    });
    if let Some(text) = text {
        e["text"] = json!(text);
        e["unmodifiedText"] = json!(key.unshifted_text().unwrap_or(text));
    }
    if let Some(command) = command {
        e["commands"] = json!([command]);
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(text: &str) -> Chord {
        Chord::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"))
    }

    fn kinds(events: &[Value]) -> Vec<(&str, &str)> {
        events
            .iter()
            .map(|e| {
                (
                    e["type"].as_str().unwrap_or(""),
                    e["key"].as_str().unwrap_or(""),
                )
            })
            .collect()
    }

    #[test]
    fn a_plain_key_types_its_text() {
        let events = chord("Enter").events();
        assert_eq!(kinds(&events), [("keyDown", "Enter"), ("keyUp", "Enter")]);
        assert_eq!(events[0]["text"], "\r");
        assert_eq!(events[0]["windowsVirtualKeyCode"], 13);
        assert_eq!(events[0]["code"], "Enter");
        assert!(events[1].get("text").is_none());
    }

    #[test]
    fn a_key_without_text_goes_down_raw() {
        let events = chord("ArrowDown").events();
        assert_eq!(
            kinds(&events),
            [("rawKeyDown", "ArrowDown"), ("keyUp", "ArrowDown")]
        );
        assert!(events[0].get("text").is_none());
    }

    #[test]
    fn modifiers_wrap_the_key_and_set_the_mask() {
        let events = chord("Control+Shift+Tab").events();
        assert_eq!(
            kinds(&events),
            [
                ("rawKeyDown", "Control"),
                ("rawKeyDown", "Shift"),
                ("rawKeyDown", "Tab"),
                ("keyUp", "Tab"),
                ("keyUp", "Shift"),
                ("keyUp", "Control"),
            ]
        );
        assert_eq!(events[0]["modifiers"], 2);
        assert_eq!(events[2]["modifiers"], 10);
        assert_eq!(events[4]["modifiers"], 2);
        assert_eq!(events[5]["modifiers"], 0);
    }

    #[test]
    fn select_all_names_the_editing_command_and_types_nothing() {
        for text in ["Control+A", "Meta+a", "Cmd+A", "ControlOrMeta+a"] {
            let events = chord(text).events();
            let key = &events[1];
            assert_eq!(key["type"], "rawKeyDown", "{text}");
            assert_eq!(key["commands"], json!(["selectAll"]), "{text}");
            assert!(key.get("text").is_none(), "{text}");
        }
        assert_eq!(
            chord("Meta+Shift+Z").events()[2]["commands"],
            json!(["redo"])
        );
        assert!(chord("Alt+A").events()[1].get("commands").is_none());
    }

    #[test]
    fn shift_types_the_shifted_character() {
        let events = chord("Shift+a").events();
        assert_eq!(events[1]["key"], "A");
        assert_eq!(events[1]["text"], "A");
        assert_eq!(events[1]["unmodifiedText"], "a");
        assert_eq!(events[1]["modifiers"], 8);
    }

    #[test]
    fn plus_can_be_the_key() {
        assert_eq!(chord("+").key.code, "Equal");
        let shift_plus = chord("Shift++");
        assert_eq!(shift_plus.modifiers, [Modifier::Shift]);
        assert_eq!(shift_plus.key.key, "+");
    }

    #[test]
    fn a_modifier_alone_is_a_key() {
        let shift = chord("Shift");
        assert!(shift.modifiers.is_empty());
        assert_eq!(shift.key.code, "ShiftLeft");
    }

    #[test]
    fn bad_chords_say_what_to_send() {
        assert_eq!(Chord::parse(" "), Err(ChordError::Empty));
        assert_eq!(
            Chord::parse("Control+"),
            Err(ChordError::NoKey("Control+".into()))
        );
        assert_eq!(
            Chord::parse("Control+Shift"),
            Err(ChordError::NoKey("Control+Shift".into()))
        );
        assert_eq!(
            Chord::parse("Hyper+A"),
            Err(ChordError::UnknownKey("Hyper".into()))
        );
        assert_eq!(
            Chord::parse("Banana"),
            Err(ChordError::UnknownKey("Banana".into()))
        );
    }
}
