//! What a click at a viewport point would press, read before the click runs.
//!
//! The broker judges every click before it runs, so it can hold one that cannot be
//! undone, such as "Send". A click by ref names its node from the snapshot. A click
//! at a point names nothing, so the broker asks here first, through a snapshot with
//! `at` set. It finds the element on top with `elementFromPoint`, as the hit test
//! before a ref click does, then climbs its accessibility chain to the nearest
//! control with [`hit::clickable`]. A canvas, or anything else with no control under
//! the point, gives an empty snapshot.

use serde_json::{Value, json};
use tandem_core::{Snapshot, SnapshotNode};
use tandem_engine::EngineError;

use super::{hit, reply};
use crate::agent::AgentPage;

/// Runs in the page. The element on top at the point, inside open shadow roots.
const AT_FN: &str = r"(function (x, y) {
  let hit = document.elementFromPoint(x, y);
  while (hit && hit.shadowRoot) {
    const inner = hit.shadowRoot.elementFromPoint(x, y);
    if (!inner || inner === hit) break;
    hit = inner;
  }
  return hit;
})";

/// Holds the remote objects this module makes, released after each read.
const GROUP: &str = "tandem-under-point";

impl AgentPage {
    /// The control a click at `x`, `y` would press, as the one node of a snapshot.
    pub(in crate::agent) async fn under_point(
        &mut self,
        x: u32,
        y: u32,
    ) -> Result<Snapshot, EngineError> {
        let devtools = self.devtools().await?;
        let params = json!({
            "expression": format!("{AT_FN}({x}, {y})"),
            "objectGroup": GROUP,
            "returnByValue": false,
        });
        let found = devtools.call("Runtime.evaluate", params).await;
        let node = match found.as_ref().ok().and_then(reply::returned_object) {
            Some(object) => self.control_of(&devtools, &object).await,
            None => None,
        };
        let release = json!({ "objectGroup": GROUP });
        if let Err(error) = devtools.call("Runtime.releaseObjectGroup", release).await {
            tracing::debug!(%error, "could not release the point's objects");
        }
        Ok(Snapshot {
            nodes: node.into_iter().collect(),
            ..Snapshot::default()
        })
    }

    /// The nearest control at or above the element `object`, without a ref.
    async fn control_of(
        &self,
        devtools: &crate::embed::devtools::DevTools,
        object: &str,
    ) -> Option<SnapshotNode> {
        let described = devtools
            .call("DOM.describeNode", json!({ "objectId": object }))
            .await
            .ok()?;
        let backend = described.pointer("/node/backendNodeId")?.as_i64()?;
        let tree = devtools
            .call(
                "Accessibility.getPartialAXTree",
                json!({ "backendNodeId": backend, "fetchRelatives": true }),
            )
            .await
            .unwrap_or(Value::Null);
        let chain = reply::ax_chain(&tree, backend);
        let control = hit::clickable(&chain)?;
        Some(SnapshotNode {
            node_ref: None,
            role: control.role.clone(),
            name: control.name.clone(),
            states: Vec::new(),
            value: None,
            url: None,
            options: Vec::new(),
            children: Vec::new(),
        })
    }
}
