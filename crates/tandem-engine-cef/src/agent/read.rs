//! Reading an agent's page: its frames' accessibility trees, through DevTools.
//!
//! Same-process frames are read from the page's own DevTools session, and each
//! out-of-process frame from its own (see `frames`). A frame that cannot be read
//! shows as an empty `iframe`. After a whole read, actions read again only what
//! changed (see `update`).

use serde_json::{Value, json};
use tandem_core::{NodeRef, Snapshot, SnapshotMode, SnapshotOptions};
use tandem_engine::EngineError;

use super::page::AgentPage;
use super::snapshot::baseline::Baseline;
use super::snapshot::live::Live;
use super::snapshot::node::Frame;
use super::snapshot::refs::Located;
use super::snapshot::{self, Entry, RawFrame, RawPage, Read};
use super::update;
use crate::embed::devtools::DevTools;
use crate::targets::FrameTarget;

/// Where raw trees are logged at trace level, to capture test fixtures.
const RAW_TARGET: &str = "tandem::ax_raw";

/// The isolated world the hidden-text check runs in.
const HIDDEN_WORLD: &str = "tandem-hidden";

/// The `draggable` elements of a session's root frame, by `backendDOMNodeId`. Empty
/// if they cannot be read: a snapshot without them only lacks refs for drag sources.
pub(super) async fn draggable(devtools: &DevTools) -> Vec<i64> {
    let list = json!({ "expression": snapshot::DRAGGABLE_EXPR, "returnByValue": false });
    elements(devtools, list).await
}

/// The elements of a frame whose text a person cannot see, by `backendDOMNodeId`.
/// Empty if they cannot be read, and then the frame's text is shown whole.
pub(super) async fn hidden(devtools: &DevTools, frame: &str) -> Vec<i64> {
    let world = json!({ "frameId": frame, "worldName": HIDDEN_WORLD });
    let context = match devtools.call("Page.createIsolatedWorld", world).await {
        Ok(reply) => reply.get("executionContextId").and_then(Value::as_i64),
        Err(error) => {
            tracing::debug!(%error, "no world for the hidden-text check");
            None
        }
    };
    let Some(context) = context else {
        return Vec::new();
    };
    let list = json!({
        "expression": snapshot::HIDDEN_EXPR,
        "contextId": context,
        "returnByValue": false,
    });
    elements(devtools, list).await
}

/// The elements of the array a `Runtime.evaluate` of `evaluate` returns, by
/// `backendDOMNodeId`. Empty if they cannot be read.
async fn elements(devtools: &DevTools, evaluate: Value) -> Vec<i64> {
    let Ok(reply) = devtools.call("Runtime.evaluate", evaluate).await else {
        return Vec::new();
    };
    if let Some(error) = reply.pointer("/exceptionDetails/exception/description") {
        tracing::debug!(%error, "element list failed");
    }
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
/// failing is an error. With `main` false the main frame's tree is not read, only
/// its URL.
async fn read_frames(
    devtools: &DevTools,
    target: Option<&FrameTarget>,
    raw: &mut RawPage,
    main: bool,
) -> Result<(), EngineError> {
    let session = devtools.session().map(str::to_owned);
    let tree = devtools.call("Page.getFrameTree", Value::Null).await?;
    for (id, url, child) in snapshot::frames(&tree) {
        // The `iframe` element of this session's root frame is in the parent's
        // session. The frames inside it have theirs here.
        let (owner_in, owner_session) = match (child, target) {
            (false, None) => {
                raw.url = url;
                if !main {
                    continue;
                }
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
        let hidden = hidden(devtools, &id).await;
        raw.frames.push(RawFrame {
            id,
            owner,
            session: session.clone(),
            owner_session,
            nodes,
            draggable,
            hidden,
        });
    }
    Ok(())
}

impl AgentPage {
    /// Every frame's raw tree: the page's own frames, then each out-of-process frame
    /// through its session. With `main` false the main frame's tree is left out.
    async fn raw_page(&mut self, main: bool) -> Result<RawPage, EngineError> {
        let devtools = self.devtools().await?;
        if !self.ax_on {
            devtools.call("DOM.enable", Value::Null).await?;
            devtools.call("Accessibility.enable", Value::Null).await?;
            self.ax_on = true;
        }
        let targets = self.frame_targets().await?;
        let mut raw = RawPage::default();
        read_frames(&devtools, None, &mut raw, main).await?;
        for target in &targets {
            let frame = devtools.at(Some(target.session.clone()));
            if let Err(error) = read_frames(&frame, Some(target), &mut raw, true).await {
                tracing::debug!(%error, "frame session not read");
            }
        }
        if main && tracing::enabled!(target: RAW_TARGET, tracing::Level::TRACE) {
            let json = serde_json::to_string(&raw).unwrap_or_default();
            tracing::trace!(target: RAW_TARGET, raw = %json, "raw accessibility trees");
        }
        Ok(raw)
    }

    /// The page as it is now, read whole. The main frame's tree is kept, so that
    /// later reads take only what changed.
    async fn read_whole(&mut self) -> Result<Read, EngineError> {
        let devtools = self.devtools().await?;
        // The tracker starts first, so what changes during the read is noted.
        let kept = update::track(&devtools).await;
        let raw = self.raw_page(true).await?;
        let url = raw.url;
        let mut frames: Vec<Frame> = raw.frames.into_iter().map(Frame::parse).collect();
        let read = snapshot::read_frames(&url, &frames.iter().collect::<Vec<_>>(), &mut self.refs);
        self.known.clone_from(&read.entries);
        self.kept = kept.filter(|_| !frames.is_empty()).map(|mut kept| {
            kept.live = Live::new(frames.swap_remove(0));
            kept
        });
        Ok(read)
    }

    /// The page as it is now, reading again only what changed since the last read.
    async fn read_changed(&mut self) -> Result<Read, EngineError> {
        if let Some(kept) = self.kept.take() {
            match self.update(kept).await {
                Ok(Some(kept)) => {
                    let raw = self.raw_page(false).await?;
                    let others: Vec<Frame> = raw.frames.into_iter().map(Frame::parse).collect();
                    let frames: Vec<&Frame> =
                        std::iter::once(&kept.live.frame).chain(&others).collect();
                    let read = snapshot::read_frames(&raw.url, &frames, &mut self.refs);
                    drop(frames);
                    self.known.clone_from(&read.entries);
                    self.kept = Some(kept);
                    return Ok(read);
                }
                Ok(None) => {}
                Err(error) => tracing::debug!(%error, "changes not read. reading the page whole"),
            }
        }
        self.read_whole().await
    }

    /// A snapshot, as `options` asks. It becomes the baseline that later actions
    /// report changes against. Always read whole.
    pub(super) async fn take_snapshot(
        &mut self,
        options: &SnapshotOptions,
    ) -> Result<Snapshot, EngineError> {
        let read = self.read_whole().await?;
        self.baseline = Some(Baseline::of(&read, options.mode));
        read.snapshot(&self.refs, options)
    }

    /// Every node in `mode`, uncut, for polling. Leaves the diff baseline alone.
    pub(super) async fn peek(&mut self, mode: SnapshotMode) -> Result<Snapshot, EngineError> {
        let read = self.read_changed().await?;
        Ok(Snapshot {
            nodes: read.all_nodes(mode),
            ..Snapshot::default()
        })
    }

    /// What changed since the last snapshot or action, if the agent took a snapshot,
    /// and whether the page reads the same, refs aside.
    pub(super) async fn changes(&mut self) -> Result<Option<(Snapshot, bool)>, EngineError> {
        let Some(old) = self.baseline.take() else {
            return Ok(None);
        };
        let read = self.read_changed().await?;
        let (text, same, next) = old.changes(&read);
        self.baseline = Some(next);
        let changes = Snapshot {
            text,
            ..Snapshot::default()
        };
        Ok(Some((changes, same)))
    }

    /// The ref of what covers a target and the controls inside it, for an
    /// `Obscured` error. Empty when the page cannot be read.
    pub(super) async fn covering(&mut self, role: &str, name: &str) -> String {
        match self.read_changed().await {
            Ok(read) => read.covering(role, name),
            Err(error) => {
                tracing::debug!(%error, "cover not read");
                String::new()
            }
        }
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
        let read = self.read_changed().await?;
        match self.refs.locate(&read.entries, node_ref) {
            Ok(located) if located.note.is_none() => Ok(located),
            // Before calling a ref gone, make sure with a whole read.
            _ => {
                let read = self.read_whole().await?;
                self.refs.locate(&read.entries, node_ref)
            }
        }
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
