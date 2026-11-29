//! Reading an agent's page: its frames' accessibility trees, through DevTools.
//!
//! Same-process frames are read from the page's own DevTools session, and each
//! out-of-process frame from its own (see `frames`). A frame that cannot be read
//! shows as an empty `iframe`.

use serde_json::{Value, json};
use tandem_core::{NodeRef, Snapshot, SnapshotMode, SnapshotOptions};
use tandem_engine::EngineError;

use super::page::AgentPage;
use super::snapshot::refs::Located;
use super::snapshot::{self, Entry, RawFrame, RawPage, Read, diff};
use crate::embed::devtools::DevTools;
use crate::targets::FrameTarget;

/// Where raw trees are logged at trace level, to capture test fixtures.
const RAW_TARGET: &str = "tandem::ax_raw";

/// The `draggable` elements of a session's root frame, by `backendDOMNodeId`. Empty
/// if they cannot be read: a snapshot without them only lacks refs for drag sources.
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

/// Reads the frames one session holds into `raw`: the page's for `None`, or an
/// out-of-process frame's and the same-process frames inside it. A frame that cannot
/// be read is left out, and shows as an empty `iframe`. Only the page's main frame
/// failing is an error.
async fn read_frames(
    devtools: &DevTools,
    target: Option<&FrameTarget>,
    raw: &mut RawPage,
) -> Result<(), EngineError> {
    let session = devtools.session().map(str::to_owned);
    let tree = devtools.call("Page.getFrameTree", Value::Null).await?;
    for (id, url, child) in snapshot::frames(&tree) {
        // The `iframe` element of this session's root frame is in the parent's
        // session. The frames inside it have theirs here.
        let (owner_in, owner_session) = match (child, target) {
            (false, None) => {
                raw.url = url;
                (None, None)
            }
            (false, Some(t)) => (Some(devtools.at(t.parent.clone())), t.parent.clone()),
            (true, _) => (Some(devtools.clone()), session.clone()),
        };
        let owner = match owner_in {
            Some(parent) => {
                let reply = parent
                    .call("DOM.getFrameOwner", json!({ "frameId": id }))
                    .await;
                match reply {
                    Ok(reply) => reply.get("backendNodeId").and_then(Value::as_i64),
                    Err(error) => {
                        tracing::debug!(%error, "frame owner not found");
                        continue;
                    }
                }
            }
            None => None,
        };
        let nodes = devtools
            .call("Accessibility.getFullAXTree", json!({ "frameId": id }))
            .await;
        let nodes = match nodes {
            Ok(mut reply) => match reply.get_mut("nodes").map(Value::take) {
                Some(Value::Array(nodes)) => nodes,
                _ => Vec::new(),
            },
            Err(error) if child || target.is_some() => {
                tracing::debug!(%error, "frame tree not read");
                continue;
            }
            Err(error) => return Err(error),
        };
        // `draggable` runs in the session's own document, its root frame.
        let draggable = if child {
            Vec::new()
        } else {
            draggable(devtools).await
        };
        raw.frames.push(RawFrame {
            id,
            owner,
            session: session.clone(),
            owner_session,
            nodes,
            draggable,
        });
    }
    Ok(())
}

impl AgentPage {
    /// Every frame's raw tree: the page's own frames, then each out-of-process frame
    /// through its session.
    async fn raw_page(&mut self) -> Result<RawPage, EngineError> {
        let devtools = self.devtools().await?;
        if !self.ax_on {
            devtools.call("DOM.enable", Value::Null).await?;
            devtools.call("Accessibility.enable", Value::Null).await?;
            self.ax_on = true;
        }
        let targets = self.frame_targets().await?;
        let mut raw = RawPage::default();
        read_frames(&devtools, None, &mut raw).await?;
        for target in &targets {
            let frame = devtools.at(Some(target.session.clone()));
            if let Err(error) = read_frames(&frame, Some(target), &mut raw).await {
                tracing::debug!(%error, "frame session not read");
            }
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
        let read = snapshot::read(&raw, &mut self.refs);
        self.known.clone_from(&read.entries);
        Ok(read)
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
    ///
    /// A node the last read saw, and still in its document, is used as it was. Only
    /// a ref whose node went needs a fresh read.
    pub(crate) async fn locate(&mut self, node_ref: &NodeRef) -> Result<Located, EngineError> {
        let known = self.known.iter().find(|e| e.node_ref == *node_ref).cloned();
        if let Some(entry) = known
            && self.connected(&entry).await
        {
            return Ok(entry.located(None));
        }
        let read = self.read().await?;
        self.refs.locate(&read.entries, node_ref)
    }

    /// True when the entry's node is still in its frame's document.
    async fn connected(&mut self, entry: &Entry) -> bool {
        let Ok(devtools) = self.devtools().await else {
            return false;
        };
        let frame = devtools.at(entry.session.clone());
        let node = json!({ "backendNodeId": entry.backend });
        let Ok(reply) = frame.call("DOM.resolveNode", node).await else {
            return false;
        };
        let Some(object) = reply.pointer("/object/objectId").and_then(Value::as_str) else {
            return false;
        };
        let check = json!({
            "objectId": object,
            "functionDeclaration": "function() { return this.isConnected; }",
            "returnByValue": true,
        });
        let alive = frame
            .call("Runtime.callFunctionOn", check)
            .await
            .is_ok_and(|r| r.pointer("/result/value") == Some(&Value::Bool(true)));
        let release = json!({ "objectId": object });
        let _ = frame.call("Runtime.releaseObject", release).await;
        alive
    }
}
