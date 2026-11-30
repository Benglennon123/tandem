//! `fill_form` on CEF, and the custom controls it drives with clicks and keys:
//! checkboxes and ARIA sliders. Choices go through `choose`.

use std::time::Duration;

use tandem_core::ActionResult;
use tandem_core::action::{FieldValue, MouseButton, TypeMode};
use tandem_core::form::{FieldInput, field_input};
use tandem_engine::EngineError;

use super::act::{enter_text, focus, join, press_named, read_state, script};
use super::state::{SLIDER_MAX_STEPS, slider_done, slider_key};
use crate::agent::AgentPage;
use crate::agent::snapshot::refs::Located;
use crate::embed::devtools::DevTools;

/// How long a slider gets to show a key press before it counts as stuck.
const SLIDER_LAG: Duration = Duration::from_millis(40);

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
        self.press(&located.node_ref, MouseButton::Left, 1, &[])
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
}
