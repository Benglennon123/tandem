//! `type_text` on CEF: get a field ready, then insert text through Chromium's text input.
//!
//! The steps, each one DevTools call:
//! 1. `Runtime.callFunctionOn` with [`PREPARE`] on the node. It focuses the field and
//!    selects what `replace` overwrites, or puts the caret at the end for `append`.
//!    Date, time, color and range inputs take no typing, so it sets their value and
//!    fires `input` and `change` instead.
//! 2. `Input.insertText` with the text, when the field was made ready for typing.
//!    Replacing with nothing presses Backspace instead, so the page sees the edit.
//! 3. Enter, through [`super::chord`], when `submit` is set.

use serde_json::{Value, json};
use tandem_core::action::TypeMode;

/// The page function that gets a field ready. `this` is the node. It returns
/// `{state, prefix?, kind?}`, read by [`Prepared::read`].
pub(crate) const PREPARE: &str = r"function(mode, text) {
  const el = this;
  const setValue = (proto) => Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, text);
  const fire = () => {
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  };
  if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) {
    if (el.disabled) return { state: 'disabled' };
    if (el.readOnly) return { state: 'readonly' };
    const set = ['date', 'time', 'datetime-local', 'month', 'week', 'color', 'range'];
    const typed = ['text', 'search', 'email', 'url', 'tel', 'password', 'number', 'textarea'];
    if (set.includes(el.type)) {
      setValue(HTMLInputElement.prototype);
      if (text !== '' && el.value === '') return { state: 'bad_value', kind: el.type };
      fire();
      return { state: 'set' };
    }
    if (!typed.includes(el.type)) return { state: 'not_editable', kind: el.type };
    el.focus();
    if (mode === 'replace') { el.select(); return { state: 'typed' }; }
    try {
      el.setSelectionRange(el.value.length, el.value.length);
      return { state: 'typed' };
    } catch (_) {
      el.select();
      return { state: 'typed', prefix: el.value };
    }
  }
  if (el.isContentEditable) {
    el.focus();
    const doc = el.ownerDocument;
    const range = doc.createRange();
    range.selectNodeContents(el);
    if (mode === 'append') range.collapse(false);
    const sel = doc.getSelection();
    sel.removeAllRanges();
    sel.addRange(range);
    return { state: 'typed' };
  }
  return { state: 'not_editable', kind: el.localName };
}";

/// The `Runtime.callFunctionOn` parameters that run [`PREPARE`] on a node.
///
/// It carries a user gesture, as a person's click into the field would. Chromium lets a
/// sandboxed frame, or one whose permissions policy turns off
/// `focus-without-user-activation`, focus itself only after one. Without it the focus
/// is dropped with no error, and the text goes nowhere.
#[must_use]
pub(crate) fn prepare(object_id: &str, mode: TypeMode, text: &str) -> Value {
    let mode = match mode {
        TypeMode::Replace => "replace",
        TypeMode::Append => "append",
    };
    json!({
        "objectId": object_id,
        "functionDeclaration": PREPARE,
        "arguments": [{ "value": mode }, { "value": text }],
        "returnByValue": true,
        "awaitPromise": false,
        "userGesture": true,
    })
}

/// What [`PREPARE`] did to the field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Prepared {
    /// Ready for typing. `prefix` is text to type first, for inputs such as `email`
    /// that have no caret position, so `append` keeps what was there.
    Typed {
        /// Text that goes before the agent's text.
        prefix: String,
    },
    /// The value was set directly. Nothing to type.
    Set,
    /// The field can't take this text. One short line for the agent.
    Refused(String),
}

impl Prepared {
    /// Reads the `result.value` of the `Runtime.callFunctionOn` call.
    #[must_use]
    pub(crate) fn read(value: &Value) -> Self {
        let kind = value["kind"].as_str().unwrap_or("element");
        match value["state"].as_str() {
            Some("typed") => Self::Typed {
                prefix: value["prefix"].as_str().unwrap_or_default().to_owned(),
            },
            Some("set") => Self::Set,
            Some("disabled") => Self::Refused("the field is disabled".into()),
            Some("readonly") => Self::Refused("the field is read only".into()),
            Some("bad_value") => Self::Refused(format!(
                "a {kind} input did not take that value. Use the format it expects, such as 2024-05-31 for a date"
            )),
            Some("not_editable") => Self::Refused(format!(
                "a {kind} takes no text. Use click, selectOption or fillForm"
            )),
            _ => Self::Refused("the field could not be read".into()),
        }
    }
}

/// What to send once the field is ready for typing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Insert {
    /// `Input.insertText` with this text.
    Text(String),
    /// Press Backspace to clear the selection, for replacing with nothing.
    Clear,
}

/// The insert step for a field [`PREPARE`] made ready, or `None` when there is
/// nothing to type, as when appending nothing.
#[must_use]
pub(crate) fn insert(mode: TypeMode, prefix: &str, text: &str) -> Option<Insert> {
    let full = format!("{prefix}{text}");
    if !full.is_empty() {
        return Some(Insert::Text(full));
    }
    (mode == TypeMode::Replace).then_some(Insert::Clear)
}

/// The `Input.insertText` parameters.
#[must_use]
pub(crate) fn insert_text(text: &str) -> Value {
    json!({ "text": text })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_passes_the_mode_and_text_to_the_page_function() {
        let p = prepare("obj-1", TypeMode::Append, "hi");
        assert_eq!(p["objectId"], "obj-1");
        assert_eq!(
            p["arguments"],
            json!([{ "value": "append" }, { "value": "hi" }])
        );
        assert_eq!(p["returnByValue"], true);
        assert!(
            p["functionDeclaration"]
                .as_str()
                .unwrap_or("")
                .starts_with("function(mode, text)")
        );
    }

    #[test]
    fn prepare_carries_a_user_gesture_so_a_sandboxed_frame_takes_focus() {
        let p = prepare("obj-1", TypeMode::Replace, "hi");
        assert_eq!(p["userGesture"], true);
    }

    #[test]
    fn page_results_become_steps_or_one_line_errors() {
        assert_eq!(
            Prepared::read(&json!({ "state": "typed" })),
            Prepared::Typed {
                prefix: String::new()
            }
        );
        assert_eq!(
            Prepared::read(&json!({ "state": "typed", "prefix": "a@" })),
            Prepared::Typed {
                prefix: "a@".into()
            }
        );
        assert_eq!(Prepared::read(&json!({ "state": "set" })), Prepared::Set);
        let Prepared::Refused(why) =
            Prepared::read(&json!({ "state": "not_editable", "kind": "checkbox" }))
        else {
            panic!("a checkbox takes no text");
        };
        assert_eq!(
            why,
            "a checkbox takes no text. Use click, selectOption or fillForm"
        );
        assert!(matches!(Prepared::read(&Value::Null), Prepared::Refused(_)));
    }

    #[test]
    fn replacing_with_nothing_clears_and_appending_nothing_does_nothing() {
        assert_eq!(insert(TypeMode::Replace, "", ""), Some(Insert::Clear));
        assert_eq!(insert(TypeMode::Append, "", ""), None);
        assert_eq!(
            insert(TypeMode::Append, "a@", "b.test"),
            Some(Insert::Text("a@b.test".into()))
        );
        assert_eq!(insert_text("hi"), json!({ "text": "hi" }));
    }
}
