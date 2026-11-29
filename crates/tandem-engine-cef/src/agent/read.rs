//! Reading an agent's page: its frames' accessibility trees, through DevTools.
//!
//! Same-process frames are read from the page's own DevTools session. A frame that
//! cannot be read, such as one in another process, shows as an empty `iframe`.

use serde_json::{Value, json};
use tandem_core::{NodeRef, Snapshot, SnapshotMode, SnapshotOptions};
use tandem_engine::EngineError;

use super::page::AgentPage;
use super::snapshot::refs::Located;
use super::snapshot::{self, RawFrame, RawPage, Read, diff};
use crate::embed::devtools::DevTools;

/// Where raw trees are logged at trace level, to capture test fixtures.
const RAW_TARGET: &str = "tandem::ax_raw";

/// The main frame's `draggable` elements, by `backendDOMNodeId`. Empty if they cannot
/// be read: a snapshot without them only lacks refs for drag sources.
async fn draggable(devtools: &DevTools) -> Vec<i64> {
    let list = json!({ "expression": snapshot::DRAGGABLE_EXPR, "returnByValue": false });
    let Ok(reply) = devtools.call("Runtime.evaluate", list).await else {
        return Vec::new();
    };
    let Some(array) = reply.pointer("/result/objectId").and_then(Value::as_str) else {
        return Vec::new();
    };
    let props = json!({ "objectId": array, "ownProperties": true });
    let elements = devtools.call("Runtime.getProperties", props).await;
    let mut out = Vec::new();
    for object in elements
        .as_ref()
        .map(snapshot::element_objects)
        .unwrap_or_default()
    {
        let node = devtools
            .call("DOM.describeNode", json!({ "objectId": object }))
            .await;
        out.extend(
            node.ok()
                .and_then(|n| n.pointer("/node/backendNodeId")?.as_i64()),
        );
    }
    let _ = devtools
        .call("Runtime.releaseObject", json!({ "objectId": array }))
        .await;
    out
}

impl AgentPage {
    /// Every frame's raw tree.
    async fn raw_page(&mut self) -> Result<RawPage, EngineError> {
        let devtools = self.devtools().await?;
        if !self.ax_on {
            devtools.call("DOM.enable", Value::Null).await?;
            devtools.call("Accessibility.enable", Value::Null).await?;
            self.ax_on = true;
        }
        let tree = devtools.call("Page.getFrameTree", Value::Null).await?;
        let mut raw = RawPage::default();
        for (id, url, child) in snapshot::frames(&tree) {
            let owner = if child {
                let reply = devtools
                    .call("DOM.getFrameOwner", json!({ "frameId": id }))
                    .await;
                match reply {
                    Ok(reply) => reply.get("backendNodeId").and_then(Value::as_i64),
                    Err(error) => {
                        tracing::debug!(%error, "frame owner not found");
                        continue;
                    }
                }
            } else {
                raw.url = url;
                None
            };
            let nodes = devtools
                .call("Accessibility.getFullAXTree", json!({ "frameId": id }))
                .await;
            let nodes = match nodes {
                Ok(mut reply) => match reply.get_mut("nodes").map(Value::take) {
                    Some(Value::Array(nodes)) => nodes,
                    _ => Vec::new(),
                },
                Err(error) if child => {
                    tracing::debug!(%error, "frame tree not read");
                    continue;
                }
                Err(error) => return Err(error),
            };
            let draggable = if child {
                Vec::new()
            } else {
                draggable(&devtools).await
            };
            raw.frames.push(RawFrame {
                id,
                owner,
                nodes,
                draggable,
            });
        }
        if tracing::enabled!(target: RAW_TARGET, tracing::Level::TRACE) {
            let json = serde_json::to_string(&raw).unwrap_or_default();
            tracing::trace!(target: RAW_TARGET, raw = %json, "raw accessibility trees");
        }
        Ok(raw)
    }

    /// The page as it is now.
    async fn read(&mut self) -> Result<Read, EngineError> {
        let raw = self.raw_page().await?;
        Ok(snapshot::read(&raw, &mut self.refs))
    }

    /// A snapshot, as `options` asks. It becomes the baseline that later actions
    /// report changes against.
    pub(super) async fn take_snapshot(
        &mut self,
        options: &SnapshotOptions,
    ) -> Result<Snapshot, EngineError> {
        let read = self.read().await?;
        self.baseline = Some((options.mode, read.lines(options.mode)));
        read.snapshot(&self.refs, options)
    }

    /// Every node in `mode`, uncut, for polling. Leaves the diff baseline alone.
    pub(super) async fn peek(&mut self, mode: SnapshotMode) -> Result<Snapshot, EngineError> {
        let read = self.read().await?;
        Ok(Snapshot {
            nodes: read.all_nodes(mode),
            ..Snapshot::default()
        })
    }

    /// What changed since the last snapshot or action, if the agent took a snapshot.
    pub(super) async fn changes(&mut self) -> Result<Option<Snapshot>, EngineError> {
        let Some((mode, old)) = self.baseline.take() else {
            return Ok(None);
        };
        let read = self.read().await?;
        let new = read.lines(mode);
        let text = diff::diff(&old, &new).unwrap_or_else(|| "nothing changed\n".to_owned());
        self.baseline = Some((mode, new));
        Ok(Some(Snapshot {
            text,
            ..Snapshot::default()
        }))
    }

    /// Where a ref points now, for actions. A gone node fails with `StaleRef`, or
    /// moves to the one node with its role and name, with a note that says so.
    pub(crate) async fn locate(&mut self, node_ref: &NodeRef) -> Result<Located, EngineError> {
        let read = self.read().await?;
        self.refs.locate(&read.entries, node_ref)
    }
}
