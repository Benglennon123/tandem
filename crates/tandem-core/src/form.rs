//! Form input an agent sends: how `type_text` treats existing text, and what a
//! `fill_form` value means for each kind of field.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What `type_text` does with the text already in the field.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TextMode {
    /// Clear the field, then type. The default.
    #[default]
    Replace,
    /// Type after what is there.
    Append,
}

/// One `fill_form` value, as the agent wrote it in JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum FieldValue {
    /// `true` or `false`, for checkboxes, switches and radios.
    Bool(bool),
    /// A number, for sliders and spinbuttons.
    Number(f64),
    /// Text, or the option to pick.
    Text(String),
}

// JSON has no NaN, so a value that came from an agent always equals itself.
impl Eq for FieldValue {}

/// What the engine does to fill one field, by the field's role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldInput {
    /// Type this text, replacing what is there.
    Text(String),
    /// Make the box checked or not, clicking only if it has to change.
    Check(bool),
    /// Pick this option, by value or label.
    Choose(String),
    /// Set this number, written as the field expects it.
    Number(String),
}

/// A value that doesn't fit its field, as one short line for the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError(String);

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for FieldError {}

/// Kinds of field, grouped by what their value means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Check,
    Radio,
    Choose,
    Number,
}

/// Maps an accessibility role, in any case, to its kind of field.
fn kind(role: &str) -> Option<Kind> {
    let kind = match role.to_ascii_lowercase().as_str() {
        "textbox" | "searchbox" | "textfield" | "textarea" | "date" | "datetime" | "inputtime"
        | "time" | "colorwell" => Kind::Text,
        "checkbox" | "switch" | "menuitemcheckbox" => Kind::Check,
        "radio" | "menuitemradio" => Kind::Radio,
        "combobox" | "listbox" | "radiogroup" | "popupbutton" => Kind::Choose,
        "slider" | "spinbutton" => Kind::Number,
        _ => return None,
    };
    Some(kind)
}

impl FieldValue {
    /// What filling a field with this role means, or why the value doesn't fit.
    ///
    /// Text goes in textboxes, `true` or `false` in checkboxes and switches, `true` on
    /// a radio picks it, an option name in a select, listbox or radio group, and a number
    /// in a slider or spinbutton. The strings `"true"` and `"false"` and numbers written
    /// as text are read too.
    ///
    /// # Errors
    ///
    /// A [`FieldError`] naming what the field takes.
    pub fn for_role(&self, role: &str) -> Result<FieldInput, FieldError> {
        let Some(kind) = kind(role) else {
            return Err(FieldError(format!(
                "fill_form can't fill a {role}. It fills textboxes, checkboxes, radios, selects and sliders"
            )));
        };
        match kind {
            Kind::Text => Ok(FieldInput::Text(self.text())),
            Kind::Choose => Ok(FieldInput::Choose(self.text())),
            Kind::Check => self.flag(role).map(FieldInput::Check),
            Kind::Radio => match self.flag(role)? {
                true => Ok(FieldInput::Check(true)),
                false => Err(FieldError(
                    "a radio can't be unchecked. Pick another option in its group".into(),
                )),
            },
            Kind::Number => self.number(role).map(FieldInput::Number),
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Bool(b) => b.to_string(),
            Self::Number(n) => format_number(*n),
            Self::Text(t) => t.clone(),
        }
    }

    fn flag(&self, role: &str) -> Result<bool, FieldError> {
        match self {
            Self::Bool(b) => Ok(*b),
            Self::Text(t) if t.eq_ignore_ascii_case("true") => Ok(true),
            Self::Text(t) if t.eq_ignore_ascii_case("false") => Ok(false),
            _ => Err(FieldError(format!("a {role} takes true or false"))),
        }
    }

    fn number(&self, role: &str) -> Result<String, FieldError> {
        let n = match self {
            Self::Number(n) => Some(*n),
            Self::Text(t) => t.trim().parse::<f64>().ok(),
            Self::Bool(_) => None,
        };
        n.filter(|n| n.is_finite())
            .map(format_number)
            .ok_or_else(|| FieldError(format!("a {role} takes a number")))
    }
}

/// Writes whole numbers without a decimal point, as `5` rather than `5.0`.
fn format_number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{n:.0}")
    } else {
        n.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(value: serde_json::Value, role: &str) -> Result<FieldInput, FieldError> {
        let value: FieldValue =
            serde_json::from_value(value).map_err(|e| FieldError(e.to_string()))?;
        value.for_role(role)
    }

    #[test]
    fn values_read_from_plain_json() -> Result<(), serde_json::Error> {
        let v: Vec<FieldValue> = serde_json::from_str(r#"[true, 3, 2.5, "hi"]"#)?;
        assert_eq!(
            v,
            [
                FieldValue::Bool(true),
                FieldValue::Number(3.0),
                FieldValue::Number(2.5),
                FieldValue::Text("hi".into())
            ]
        );
        Ok(())
    }

    #[test]
    fn textboxes_take_text_and_anything_written_as_text() {
        assert_eq!(
            fill("Ada".into(), "textbox"),
            Ok(FieldInput::Text("Ada".into()))
        );
        assert_eq!(
            fill(42.into(), "searchbox"),
            Ok(FieldInput::Text("42".into()))
        );
        assert_eq!(
            fill("2024-05-31".into(), "date"),
            Ok(FieldInput::Text("2024-05-31".into()))
        );
    }

    #[test]
    fn checkboxes_and_switches_take_true_or_false() {
        assert_eq!(fill(true.into(), "checkbox"), Ok(FieldInput::Check(true)));
        assert_eq!(fill("False".into(), "switch"), Ok(FieldInput::Check(false)));
        let err = fill("yes please".into(), "checkbox").err();
        assert_eq!(
            err.map(|e| e.to_string()),
            Some("a checkbox takes true or false".into())
        );
    }

    #[test]
    fn a_radio_can_only_be_picked() {
        assert_eq!(fill(true.into(), "radio"), Ok(FieldInput::Check(true)));
        assert!(fill(false.into(), "radio").is_err());
        assert_eq!(
            fill("Express".into(), "radiogroup"),
            Ok(FieldInput::Choose("Express".into()))
        );
    }

    #[test]
    fn selects_take_the_option() {
        assert_eq!(
            fill("Blue".into(), "combobox"),
            Ok(FieldInput::Choose("Blue".into()))
        );
        assert_eq!(
            fill("Blue".into(), "ComboBox"),
            Ok(FieldInput::Choose("Blue".into()))
        );
        assert_eq!(
            fill(2.into(), "listbox"),
            Ok(FieldInput::Choose("2".into()))
        );
    }

    #[test]
    fn sliders_take_a_number_even_written_as_text() {
        assert_eq!(fill(7.into(), "slider"), Ok(FieldInput::Number("7".into())));
        assert_eq!(
            fill(0.25.into(), "spinbutton"),
            Ok(FieldInput::Number("0.25".into()))
        );
        assert_eq!(
            fill(" 12 ".into(), "slider"),
            Ok(FieldInput::Number("12".into()))
        );
        assert!(fill("loud".into(), "slider").is_err());
        assert!(fill(true.into(), "slider").is_err());
    }

    #[test]
    fn other_roles_say_what_fill_form_fills() {
        let err = fill("x".into(), "button").err().map(|e| e.to_string());
        assert_eq!(
            err.as_deref(),
            Some(
                "fill_form can't fill a button. It fills textboxes, checkboxes, radios, selects and sliders"
            )
        );
    }

    #[test]
    fn text_mode_defaults_to_replace() -> Result<(), serde_json::Error> {
        assert_eq!(TextMode::default(), TextMode::Replace);
        assert_eq!(
            serde_json::from_str::<TextMode>(r#""append""#)?,
            TextMode::Append
        );
        Ok(())
    }
}
