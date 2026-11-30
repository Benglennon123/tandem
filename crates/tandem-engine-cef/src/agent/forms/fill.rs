//! `fill_form` on CEF, and the custom controls it and `select_option` drive with
//! clicks and keys: checkboxes, ARIA sliders, comboboxes, listboxes and radio groups.

use std::time::Duration;

use serde_json::json;
use tandem_core::action::{FieldValue, MouseButton, TypeMode};
use tandem_core::form::{FieldInput, field_input};
use tandem_core::{ActionResult, NodeRef};
use tandem_engine::EngineError;

use super::act::{call_on, enter_text, focus, join, press_named, resolve, script};
use super::pick::{Picked, choices, pick};
use super::state::{NodeState, SLIDER_MAX_STEPS, slider_done, slider_key, state};
use crate::agent::AgentPage;
use crate::agent::pointer::reply;
use crate::agent::snapshot::refs::Located;
use crate::embed::devtools::DevTools;

/// How long a slider gets to show a key press before it counts as stuck.
const SLIDER_LAG: Duration = Duration::from_millis(40);

/// What the control `backend` holds now.
pub(super) async fn read_state(
    devtools: &DevTools,
    backend: i64,
) -> Result<NodeState, EngineError> {
    let object = resolve(devtools, backend).await?;
    Ok(NodeState::read(&call_on(devtools, state(&object)).await?))
}

/// The ref of node `backend` in the same frame as `like`.
fn ref_beside(like: &NodeRef, backend: i64) -> NodeRef {
    match like.as_str().split_once('e') {
        Some((frame, _)) if frame.starts_with('f') => NodeRef(format!("{frame}e{backend}")),
        _ => NodeRef(format!("e{backend}")),
    }
}

impl AgentPage {
    /// Fills each field by its role. Every value is checked before any field changes.
    pub(in crate::agent) async fn fill(
        &mut self,
        fields: &[FieldValue],
    ) -> Result<ActionResult, EngineError> {
        if fields.is_empty() {
            return Err(script("fillForm needs at least one field"));
        }
        let mut plan = Vec::with_capacity(fields.len());
        for field in fields {
            let located = self.locate(&field.target).await?;
            let input = field_input(&located.role, &field.value)
                .map_err(|e| script(format!("{}: {e}", field.target)))?;
            plan.push((located, input));
        }
        let devtools = self.input_devtools().await?;
        let watch = self.watch().await?;
        let mut notes = Vec::new();
        for (located, input) in &plan {
            // Each field is read and set through its own frame's session.
            let devtools = devtools.at(located.session.clone());
            let note = match input {
                FieldInput::Text(text) => {
                    self.enter_field(&devtools, located, TypeMode::Replace, text)
                        .await?;
                    None
                }
                FieldInput::Check(want) => self.check(&devtools, located, *want).await?,
                FieldInput::Choose(value) => {
                    self.choose(&devtools, located, std::slice::from_ref(value))
                        .await?
                }
                FieldInput::Number(n) => self.set_number(&devtools, located, n).await?,
            };
            notes.push(located.note.clone());
            notes.push(note.map(|n| format!("{}: {n}", located.node_ref)));
        }
        self.settled(watch).await?;
        self.noted(join(notes)).await
    }

    /// Clicks a checkbox, switch or radio if it is not already `want`.
    async fn check(
        &mut self,
        devtools: &DevTools,
        located: &Located,
        want: bool,
    ) -> Result<Option<String>, EngineError> {
        if read_state(devtools, located.backend).await?.checked == want {
            return Ok(None);
        }
        self.click(&located.node_ref, MouseButton::Left, 1, &[])
            .await?;
        if read_state(devtools, located.backend).await?.checked == want {
            Ok(None)
        } else {
            Err(script(format!(
                "clicking {} did not change it. Click its label instead",
                located.node_ref
            )))
        }
    }

    /// Sets a slider or spinbutton. Native inputs take the number as text. ARIA sliders
    /// get arrow keys until they reach it, or as near as their steps allow.
    async fn set_number(
        &mut self,
        devtools: &DevTools,
        located: &Located,
        n: &str,
    ) -> Result<Option<String>, EngineError> {
        let start = read_state(devtools, located.backend).await?;
        if start.native || start.editable {
            enter_text(devtools, located.backend, TypeMode::Replace, n).await?;
            return Ok(None);
        }
        let target: f64 = n.parse().map_err(|_| script("a slider takes a number"))?;
        let mut now = start.now.ok_or_else(|| {
            script("the slider says no value. Use pressKey with arrow keys on it")
        })?;
        focus(devtools, located.backend).await?;
        for _ in 0..SLIDER_MAX_STEPS {
            let Some(key) = slider_key(now, target) else {
                break;
            };
            press_named(devtools, key).await?;
            let mut after = read_state(devtools, located.backend)
                .await?
                .now
                .unwrap_or(now);
            if (after - now).abs() < 1e-9 {
                tokio::time::sleep(SLIDER_LAG).await;
                after = read_state(devtools, located.backend)
                    .await?
                    .now
                    .unwrap_or(now);
            }
            let done = slider_done(now, after, target);
            now = after;
            if done {
                break;
            }
        }
        Ok(((now - target).abs() > 1e-9)
            .then(|| format!("set to {now}, the nearest it goes to {n}")))
    }

    /// Picks `value` in a custom combobox, listbox or radio group. An editable combobox
    /// gets the value typed first, so its list shows matches.
    pub(super) async fn choose_custom(
        &mut self,
        devtools: &DevTools,
        located: &Located,
        value: &str,
    ) -> Result<Option<String>, EngineError> {
        let role = located.role.to_ascii_lowercase();
        let (within, option) = match role.as_str() {
            "radiogroup" => (Some(located.backend), "radio"),
            "listbox" => (Some(located.backend), "option"),
            _ => (None, "option"),
        };
        let mut typed = false;
        let mut opened = false;
        if within.is_none() {
            let watch = self.watch().await?;
            if read_state(devtools, located.backend).await?.editable {
                enter_text(devtools, located.backend, TypeMode::Replace, value).await?;
                typed = true;
                self.settled(watch).await?;
            } else {
                drop(watch);
                self.click(&located.node_ref, MouseButton::Left, 1, &[])
                    .await?;
                opened = true;
            }
        }
        let root = match within {
            Some(backend) => backend,
            None if located.node_ref.as_str().starts_with('f') => located.backend,
            None => {
                let doc = devtools
                    .call("DOM.getDocument", json!({ "depth": 0 }))
                    .await?;
                reply::document_node(&doc).ok_or_else(|| script("the page has no document"))?
            }
        };
        let query = json!({ "backendNodeId": root, "role": option });
        let found = choices(&devtools.call("Accessibility.queryAXTree", query).await?);
        match pick(&found, value) {
            Picked::One(backend) => {
                let target = ref_beside(&located.node_ref, backend);
                self.click(&target, MouseButton::Left, 1, &[]).await?;
                Ok(None)
            }
            Picked::Refused(why) if typed => Ok(Some(format!("typed {value:?}, but {why}"))),
            Picked::Refused(why) => {
                if opened {
                    press_named(devtools, "Escape").await?;
                }
                Err(script(why))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn option_refs_stay_in_their_frame() {
        assert_eq!(ref_beside(&NodeRef::from("e12"), 40).as_str(), "e40");
        assert_eq!(ref_beside(&NodeRef::from("f2e12"), 40).as_str(), "f2e40");
    }
}
