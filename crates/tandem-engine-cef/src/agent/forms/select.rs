//! `select_option` on a native `<select>`: pick options by value or label, then fire
//! `input` and `change`, as a person choosing from the list would.
//!
//! A node that is not a `<select>` comes back as [`Selected::NotSelect`], and the
//! caller drives it as a custom combobox with clicks and keys instead.
//!
//! A click on an option of a dropdown `<select>` comes here too. Chromium draws that
//! list outside the page, so the option has no box for a click to reach.

use serde_json::{Value, json};

/// The page function that picks the options. `this` is the node. Each wanted value
/// matches an option's value, then its label, then its label ignoring case and spaces.
pub(crate) const SELECT: &str = r"function(values) {
  const el = this;
  if (!(el instanceof HTMLSelectElement)) return { kind: 'not_select' };
  if (el.disabled) return { kind: 'disabled' };
  const options = [...el.options];
  const norm = (s) => s.trim().replace(/\s+/g, ' ').toLowerCase();
  const picked = [];
  for (const v of values) {
    const o = options.find((o) => o.value === v)
      || options.find((o) => o.label === v)
      || options.find((o) => norm(o.label) === norm(v));
    if (!o) return { kind: 'missing', value: v, options: options.slice(0, 20).map((o) => o.label), more: Math.max(0, options.length - 20) };
    if (o.disabled) return { kind: 'disabled_option', value: v };
    if (!picked.includes(o)) picked.push(o);
  }
  if (picked.length > 1 && !el.multiple) return { kind: 'single' };
  for (const o of options) o.selected = picked.includes(o);
  el.dispatchEvent(new Event('input', { bubbles: true }));
  el.dispatchEvent(new Event('change', { bubbles: true }));
  return { kind: 'ok', selected: picked.map((o) => o.label) };
}";

/// The `Runtime.callFunctionOn` parameters that run [`SELECT`] on a node.
#[must_use]
pub(crate) fn select(object_id: &str, values: &[String]) -> Value {
    json!({
        "objectId": object_id,
        "functionDeclaration": SELECT,
        "arguments": [{ "value": values }],
        "returnByValue": true,
        "awaitPromise": false,
    })
}

/// The page function that chooses the option `this` when it belongs to a dropdown
/// `<select>`, as a person clicking it in the list would, and closes the list if it is
/// open, so it never shows on the human's screen. A list box draws its options
/// in the page, so a click reaches them and they come back as `not_select`.
pub(crate) const CLICK_OPTION: &str = r"function() {
  const o = this;
  const el = o instanceof HTMLOptionElement ? o.closest('select') : null;
  if (!el || el.multiple || el.size > 1) return { kind: 'not_select' };
  if (el.disabled) return { kind: 'disabled' };
  if (o.disabled) return { kind: 'disabled_option', value: o.label };
  if (!o.selected) {
    o.selected = true;
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  }
  // A person's choice closes the list. Moving focus off and back closes it too.
  let open = false;
  try { open = el.matches(':open'); } catch (_) {}
  if (open) { el.blur(); el.focus(); }
  return { kind: 'ok', selected: [o.label] };
}";

/// The `Runtime.callFunctionOn` parameters that run [`CLICK_OPTION`] on a node.
#[must_use]
pub(crate) fn click_option(object_id: &str) -> Value {
    json!({
        "objectId": object_id,
        "functionDeclaration": CLICK_OPTION,
        "returnByValue": true,
        "awaitPromise": false,
    })
}

/// What [`SELECT`] or [`CLICK_OPTION`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Selected {
    /// These options are now selected, by label.
    Done(Vec<String>),
    /// The node is not a native `<select>`.
    NotSelect,
    /// Nothing changed. One short line for the agent.
    Refused(String),
}

impl Selected {
    /// Reads the `result.value` of the `Runtime.callFunctionOn` call.
    #[must_use]
    pub(crate) fn read(value: &Value) -> Self {
        let wanted = value["value"].as_str().unwrap_or_default();
        match value["kind"].as_str() {
            Some("ok") => Self::Done(strings(&value["selected"])),
            Some("not_select") => Self::NotSelect,
            Some("disabled") => Self::Refused("the select is disabled".into()),
            Some("disabled_option") => Self::Refused(format!("option {wanted:?} is disabled")),
            Some("single") => {
                Self::Refused("this select takes one option. Pass a single value".into())
            }
            Some("missing") => {
                let options = strings(&value["options"]);
                let more = value["more"].as_u64().unwrap_or(0);
                let mut list = options
                    .iter()
                    .map(|o| format!("{o:?}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                if more > 0 {
                    list.push_str(&format!(" and {more} more"));
                }
                Self::Refused(format!("no option {wanted:?}. Options: {list}"))
            }
            _ => Self::Refused("the select could not be read".into()),
        }
    }
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_passes_the_values_as_one_argument() {
        let p = select("obj-2", &["red".into(), "Blue".into()]);
        assert_eq!(p["objectId"], "obj-2");
        assert_eq!(p["arguments"], json!([{ "value": ["red", "Blue"] }]));
        assert_eq!(p["returnByValue"], true);
    }

    #[test]
    fn a_clicked_option_runs_on_itself_with_no_arguments() {
        let p = click_option("opt-7");
        assert_eq!(p["objectId"], "opt-7");
        assert_eq!(p["functionDeclaration"], CLICK_OPTION);
        assert!(p.get("arguments").is_none());
        let refused = Selected::read(&json!({ "kind": "disabled_option", "value": "March" }));
        assert_eq!(
            refused,
            Selected::Refused("option \"March\" is disabled".into())
        );
    }

    #[test]
    fn a_pick_returns_the_labels() {
        let done = Selected::read(&json!({ "kind": "ok", "selected": ["Red", "Blue"] }));
        assert_eq!(done, Selected::Done(vec!["Red".into(), "Blue".into()]));
        assert_eq!(
            Selected::read(&json!({ "kind": "not_select" })),
            Selected::NotSelect
        );
    }

    #[test]
    fn a_missing_option_lists_what_there_is() {
        let missing = Selected::read(&json!({
            "kind": "missing", "value": "Mauve", "options": ["Red", "Blue"], "more": 3,
        }));
        assert_eq!(
            missing,
            Selected::Refused(r#"no option "Mauve". Options: "Red", "Blue" and 3 more"#.into())
        );
        let single = Selected::read(&json!({ "kind": "single" }));
        assert!(matches!(single, Selected::Refused(s) if s.contains("one option")));
        assert!(matches!(Selected::read(&Value::Null), Selected::Refused(_)));
    }
}
