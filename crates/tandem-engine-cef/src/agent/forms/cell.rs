//! Text into a field, grid cells included.
//!
//! A `gridcell` or `cell` that is not editable itself opens an editor of its own, as
//! spreadsheet grids do. It gets a double click, or Enter when that opens nothing, and
//! the text goes into the editor that took focus, which Enter then commits.

use serde_json::json;
use tandem_core::action::{MouseButton, TypeMode};
use tandem_engine::EngineError;

use super::act::{enter_text, focus, press_named, script};
use super::fill::read_state;
use crate::agent::AgentPage;
use crate::agent::snapshot::refs::Located;
use crate::embed::devtools::DevTools;

/// Whether a role names a grid or table cell.
fn is_cell(role: &str) -> bool {
    matches!(role.to_ascii_lowercase().as_str(), "gridcell" | "cell")
}

/// The focused node in the frame, when it takes typing.
async fn editor(devtools: &DevTools) -> Result<Option<i64>, EngineError> {
    let found = devtools
        .call(
            "Runtime.evaluate",
            json!({ "expression": "document.activeElement" }),
        )
        .await?;
    let Some(object) = found.pointer("/result/objectId").and_then(|v| v.as_str()) else {
        return Ok(None);
    };
    let node = devtools
        .call("DOM.describeNode", json!({ "objectId": object }))
        .await?;
    let Some(backend) = node.pointer("/node/backendNodeId").and_then(|v| v.as_i64()) else {
        return Ok(None);
    };
    Ok(read_state(devtools, backend)
        .await?
        .editable
        .then_some(backend))
}

impl AgentPage {
    /// Puts `text` in the field `located`. A grid cell is opened, filled and committed
    /// with Enter, and then this returns true.
    pub(super) async fn enter_field(
        &mut self,
        devtools: &DevTools,
        located: &Located,
        mode: TypeMode,
        text: &str,
    ) -> Result<bool, EngineError> {
        if !is_cell(&located.role) || read_state(devtools, located.backend).await?.editable {
            enter_text(devtools, located.backend, mode, text).await?;
            return Ok(false);
        }
        self.click(&located.node_ref, MouseButton::Left, 2, &[])
            .await?;
        let mut opened = editor(devtools).await?;
        if opened.is_none() {
            // Some grids open a cell on Enter rather than a double click.
            focus(devtools, located.backend).await?;
            press_named(devtools, "Enter").await?;
            opened = editor(devtools).await?;
        }
        let Some(backend) = opened else {
            return Err(script(format!(
                "{} opened no editor on a double click or Enter. Click it, then type",
                located.node_ref
            )));
        };
        enter_text(devtools, backend, mode, text).await?;
        press_named(devtools, "Enter").await?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cells_open_an_editor() {
        assert!(is_cell("gridcell") && is_cell("Cell"));
        assert!(!is_cell("textbox") && !is_cell("columnheader"));
    }
}
