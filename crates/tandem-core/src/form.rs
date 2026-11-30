//! What a `fill_form` value means for each kind of field, by its accessibility role.

use std::fmt;

use serde::{Deserialize, Deserializer};

/// What the engine does to fill one field.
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
        | "time" | "colorwell" | "gridcell" | "cell" => Kind::Text,
        "checkbox" | "switch" | "menuitemcheckbox" => Kind::Check,
        "radio" | "menuitemradio" => Kind::Radio,
        "combobox" | "listbox" | "radiogroup" | "popupbutton" => Kind::Choose,
        "slider" | "spinbutton" => Kind::Number,
        _ => return None,
    };
    Some(kind)
}

/// Whether `fillForm` can fill a node with this role.
#[must_use]
pub fn fillable(role: &str) -> bool {
    kind(role).is_some()
}

/// What filling a field with this role and value means, or why the value doesn't fit.
///
/// Text goes in textboxes and grid cells, `true` or `false` in checkboxes and switches, `true` on a
/// radio picks it, an option name in a select, listbox or radio group, and a number in
/// a slider or spinbutton.
///
/// # Errors
///
/// A [`FieldError`] naming what the field takes.
pub fn field_input(role: &str, value: &str) -> Result<FieldInput, FieldError> {
    let Some(kind) = kind(role) else {
        return Err(FieldError(format!(
            "fillForm can't fill a {role}. It fills textboxes, checkboxes, radios, selects, sliders and grid cells"
        )));
    };
    match kind {
        Kind::Text => Ok(FieldInput::Text(value.to_owned())),
        Kind::Choose => Ok(FieldInput::Choose(value.to_owned())),
        Kind::Check => flag(role, value).map(FieldInput::Check),
        Kind::Radio => match flag(role, value)? {
            true => Ok(FieldInput::Check(true)),
            false => Err(FieldError(
                "a radio can't be unchecked. Pick another option in its group".into(),
            )),
        },
        Kind::Number => number(role, value).map(FieldInput::Number),
    }
}

fn flag(role: &str, value: &str) -> Result<bool, FieldError> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(FieldError(format!("a {role} takes true or false"))),
    }
}

fn number(role: &str, value: &str) -> Result<String, FieldError> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .map(format_number)
        .ok_or_else(|| FieldError(format!("a {role} takes a number")))
}

/// Writes whole numbers without a decimal point, as `5` rather than `5.0`.
fn format_number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{n:.0}")
    } else {
        n.to_string()
    }
}

/// Reads a JSON string, boolean or number as text, so agents can write `true` or `7`
/// for a field's value.
///
/// # Errors
///
/// Any other JSON, such as an object.
pub fn scalar_text<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Scalar {
        Text(String),
        Bool(bool),
        Int(i64),
        Float(f64),
    }
    Ok(match Scalar::deserialize(d)? {
        Scalar::Text(t) => t,
        Scalar::Bool(b) => b.to_string(),
        Scalar::Int(i) => i.to_string(),
        Scalar::Float(f) => format_number(f),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textboxes_take_text() {
        assert_eq!(
            field_input("textbox", "Ada"),
            Ok(FieldInput::Text("Ada".into()))
        );
        assert_eq!(
            field_input("date", "2024-05-31"),
            Ok(FieldInput::Text("2024-05-31".into()))
        );
    }

    #[test]
    fn checkboxes_and_switches_take_true_or_false() {
        assert_eq!(field_input("checkbox", "true"), Ok(FieldInput::Check(true)));
        assert_eq!(field_input("switch", "False"), Ok(FieldInput::Check(false)));
        let err = field_input("checkbox", "yes please").err();
        assert_eq!(
            err.map(|e| e.to_string()),
            Some("a checkbox takes true or false".into())
        );
    }

    #[test]
    fn a_radio_can_only_be_picked() {
        assert_eq!(field_input("radio", "true"), Ok(FieldInput::Check(true)));
        assert!(field_input("radio", "false").is_err());
        assert_eq!(
            field_input("radiogroup", "Express"),
            Ok(FieldInput::Choose("Express".into()))
        );
    }

    #[test]
    fn selects_take_the_option() {
        assert_eq!(
            field_input("ComboBox", "Blue"),
            Ok(FieldInput::Choose("Blue".into()))
        );
        assert_eq!(
            field_input("listbox", "2"),
            Ok(FieldInput::Choose("2".into()))
        );
    }

    #[test]
    fn sliders_take_a_number() {
        assert_eq!(
            field_input("slider", "7"),
            Ok(FieldInput::Number("7".into()))
        );
        assert_eq!(
            field_input("spinbutton", "0.25"),
            Ok(FieldInput::Number("0.25".into()))
        );
        assert_eq!(
            field_input("slider", " 12.0 "),
            Ok(FieldInput::Number("12".into()))
        );
        assert!(field_input("slider", "loud").is_err());
    }

    #[test]
    fn a_grid_cell_takes_text() {
        assert_eq!(
            field_input("gridcell", "1715.04"),
            Ok(FieldInput::Text("1715.04".into()))
        );
    }

    #[test]
    fn other_roles_say_what_fill_form_fills() {
        let err = field_input("button", "x").err().map(|e| e.to_string());
        assert_eq!(
            err.as_deref(),
            Some(
                "fillForm can't fill a button. It fills textboxes, checkboxes, radios, selects, sliders and grid cells"
            )
        );
    }

    #[test]
    fn values_read_from_any_json_scalar() -> Result<(), serde_json::Error> {
        #[derive(Deserialize)]
        struct V(#[serde(deserialize_with = "scalar_text")] String);
        let read = |s: &str| serde_json::from_str::<V>(s).map(|v| v.0);
        assert_eq!(read("true")?, "true");
        assert_eq!(read("7")?, "7");
        assert_eq!(read("2.5")?, "2.5");
        assert_eq!(read(r#""hi""#)?, "hi");
        assert!(read("{}").is_err());
        Ok(())
    }
}
