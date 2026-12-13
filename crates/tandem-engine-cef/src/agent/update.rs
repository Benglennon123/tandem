//! Reading only what changed. A full read of a long page takes a second or more, so
//! after one, the main frame's tree is kept, and a tracker in an isolated world notes
//! where the DOM changes (`changes.js`). The next action's result reads those
//! subtrees again and puts them in the kept tree. Other frames, which are small, are
//! read whole each time.
//!
//! A subtree is read one level at a time, with `Accessibility.getPartialAXTree` and
//! `getChildAXNodes`. `queryAXTree` would read it in one call, but it waits for the
//! page to draw a frame, and an agent's tab is often hidden and draws none.
//!
//! The whole page is read again after a new document, when the tracker is gone or
//! says too much changed, or when a change cannot be placed in the tree. Snapshots
//! the agent asks for are always read whole.

use std::collections::HashSet;

use serde_json::{Value, json};
use tandem_engine::EngineError;

use super::navigation;
use super::page::AgentPage;
use super::snapshot::live::{Live, Put};
use super::snapshot::node::holds_frame;
use crate::embed::devtools::DevTools;

/// The tracker, run once per document in its own world.
const TRACKER: &str = include_str!("changes.js");

/// The isolated world the tracker runs in, and the group its objects are in.
const WORLD: &str = "tandem-changes";

/// Asks the tracker what changed, given the most places worth reading. A world
/// without it says read everything.
fn take_expr(most: usize) -> String {
    format!("globalThis.__tandemChanges ? globalThis.__tandemChanges.take({most}) : 'no tracker'")
}

/// The most changed places worth reading one by one, for a tree of `nodes`. Each
/// costs a few calls, so a short page is soon cheaper to read whole.
fn most_places(nodes: usize) -> usize {
    (nodes / 100).clamp(16, 500)
}

/// Gives an element's parent, across a shadow root to its host.
const PARENT: &str = "function () { const p = this.parentNode; return p && p.nodeType === 11 ? p.host : this.parentElement; }";

/// Most steps up from a changed element to one the tree holds.
const CLIMB: usize = 32;

/// Most rounds of reading children the tree lacks.
const HOLE_ROUNDS: usize = 16;

/// Most nodes read for one changed place. More, and the page is read whole.
const SUBTREE_MAX: usize = 4000;

/// The main frame's tree from the last read, and how to ask what changed since.
#[derive(Debug)]
pub(crate) struct Kept {
    /// The tree.
    pub(crate) live: Live,
    /// The tracker's execution context.
    context: i64,
    /// The loader of the document the tree is of.
    loader: String,
}

/// Where the tracker says the page changed.
enum Taken {
    Nothing,
    Everything,
    Places {
        /// Elements whose subtrees changed.
        subtrees: Vec<String>,
        /// Elements whose own node or list of children changed.
        owners: Vec<String>,
    },
}

/// The nodes of a reply, such as `queryAXTree`'s.
fn nodes(mut reply: Value) -> Vec<Value> {
    match reply.get_mut("nodes").map(Value::take) {
        Some(Value::Array(nodes)) => nodes,
        _ => Vec::new(),
    }
}

/// The main frame's ID and loader, now.
async fn main_document(devtools: &DevTools) -> Result<(String, String), EngineError> {
    let tree = devtools.call("Page.getFrameTree", Value::Null).await?;
    navigation::main_document(&tree).ok_or(EngineError::Closed)
}

/// Starts the tracker in the main frame's document. `None` if it cannot run there,
/// and then every read is whole.
pub(super) async fn track(devtools: &DevTools) -> Option<Kept> {
    let started = async {
        let (frame, loader) = main_document(devtools).await?;
        let world = devtools
            .call(
                "Page.createIsolatedWorld",
                json!({ "frameId": frame, "worldName": WORLD }),
            )
            .await?;
        let context = world
            .get("executionContextId")
            .and_then(Value::as_i64)
            .ok_or(EngineError::Closed)?;
        let run = json!({ "expression": TRACKER, "contextId": context });
        let reply = devtools.call("Runtime.evaluate", run).await?;
        if reply.get("exceptionDetails").is_some() {
            return Err(EngineError::Script(
                "the change tracker did not start".into(),
            ));
        }
        tracing::debug!(context, "change tracker started");
        Ok::<_, EngineError>(Kept {
            live: Live::default(),
            context,
            loader,
        })
    };
    match started.await {
        Ok(kept) => Some(kept),
        Err(error) => {
            tracing::debug!(%error, "no change tracker. reading pages whole");
            None
        }
    }
}

async fn take(devtools: &DevTools, context: i64, most: usize) -> Result<Taken, EngineError> {
    let ask = json!({ "expression": take_expr(most), "contextId": context, "objectGroup": WORLD });
    let reply = devtools.call("Runtime.evaluate", ask).await?;
    if reply.get("exceptionDetails").is_some() {
        return Ok(Taken::Everything);
    }
    let Some(array) = reply.pointer("/result/objectId").and_then(Value::as_str) else {
        let value = reply.pointer("/result/value");
        if value.and_then(Value::as_i64) == Some(0) {
            return Ok(Taken::Nothing);
        }
        let why = value.and_then(Value::as_str).unwrap_or("no answer");
        tracing::debug!(why, "the page is read whole");
        return Ok(Taken::Everything);
    };
    let props = json!({ "objectId": array, "ownProperties": true });
    let reply = devtools.call("Runtime.getProperties", props).await?;
    let mut count = None;
    let mut elements = Vec::new();
    for prop in reply
        .get("result")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(index) = prop
            .get("name")
            .and_then(Value::as_str)
            .and_then(|n| n.parse::<usize>().ok())
        else {
            continue;
        };
        if index == 0 {
            count = prop.pointer("/value/value").and_then(Value::as_u64);
        } else if let Some(object) = prop.pointer("/value/objectId").and_then(Value::as_str) {
            elements.push((index, object.to_owned()));
        }
    }
    let Some(count) = count.and_then(|c| usize::try_from(c).ok()) else {
        return Ok(Taken::Everything);
    };
    elements.sort();
    let mut objects: Vec<String> = elements.into_iter().map(|(_, o)| o).collect();
    let owners = objects.split_off(count.min(objects.len()));
    Ok(Taken::Places {
        subtrees: objects,
        owners,
    })
}

/// An element's parent element, or `None` at the top.
async fn parent(devtools: &DevTools, object: &str) -> Result<Option<String>, EngineError> {
    let call = json!({ "objectId": object, "functionDeclaration": PARENT, "objectGroup": WORLD });
    let reply = devtools.call("Runtime.callFunctionOn", call).await?;
    Ok(reply
        .pointer("/result/objectId")
        .and_then(Value::as_str)
        .map(str::to_owned))
}

/// The children of each node, read at once. The tree never holds what is under a
/// text or an `iframe`, so those are not asked.
async fn children_of(devtools: &DevTools, level: &[Value]) -> Result<Vec<Value>, EngineError> {
    let mut reads = tokio::task::JoinSet::new();
    for (i, node) in level.iter().enumerate() {
        let role = node.pointer("/role/value").and_then(Value::as_str);
        let empty = node
            .get("childIds")
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty);
        let Some(id) = node.get("nodeId").and_then(Value::as_str) else {
            continue;
        };
        if empty || role.is_some_and(|r| r == "StaticText" || holds_frame(r)) {
            continue;
        }
        let devtools = devtools.clone();
        let ask = json!({ "id": id });
        reads.spawn(async move {
            let reply = devtools.call("Accessibility.getChildAXNodes", ask).await;
            (i, reply)
        });
    }
    let mut out: Vec<(usize, Vec<Value>)> = Vec::new();
    while let Some(done) = reads.join_next().await {
        let (i, reply) = done.map_err(|e| EngineError::Script(e.to_string()))?;
        out.push((i, nodes(reply?)));
    }
    out.sort_by_key(|(i, _)| *i);
    Ok(out.into_iter().flat_map(|(_, n)| n).collect())
}

/// An element's accessibility subtree, its root first. `None` if it is too large.
async fn read_subtree(
    devtools: &DevTools,
    object: &str,
) -> Result<Option<Vec<Value>>, EngineError> {
    let partial = json!({ "objectId": object, "fetchRelatives": false });
    let mut level = nodes(
        devtools
            .call("Accessibility.getPartialAXTree", partial)
            .await?,
    );
    level.truncate(1);
    let mut all = Vec::new();
    while !level.is_empty() {
        let next = children_of(devtools, &level).await?;
        all.append(&mut level);
        if all.len() + next.len() > SUBTREE_MAX {
            return Ok(None);
        }
        level = next;
    }
    Ok(Some(all))
}

/// Reads one changed subtree again into `live`, from the nearest element up that
/// the tree holds. The ID of its root, or `None` if no element up is in the tree.
async fn put_subtree(
    devtools: &DevTools,
    live: &mut Live,
    mut object: String,
) -> Result<Option<String>, EngineError> {
    for _ in 0..CLIMB {
        let Some(found) = read_subtree(devtools, &object).await? else {
            return Ok(None);
        };
        match live.put_subtree(found) {
            Put::Replaced(root) => return Ok(Some(root)),
            Put::Added { root, parent } => {
                read_children(devtools, live, &parent).await?;
                return Ok(Some(root));
            }
            Put::Unplaced => match parent(devtools, &object).await? {
                Some(up) => object = up,
                None => return Ok(None),
            },
        }
    }
    Ok(None)
}

/// Reads one changed element's own node again, from the nearest element up that the
/// tree holds. Its subtree stays, and children it lacks are read as holes.
async fn put_owner(
    devtools: &DevTools,
    live: &mut Live,
    mut object: String,
) -> Result<Option<String>, EngineError> {
    for _ in 0..CLIMB {
        let partial = json!({ "objectId": object, "fetchRelatives": false });
        let found = nodes(
            devtools
                .call("Accessibility.getPartialAXTree", partial)
                .await?,
        );
        let known = found
            .first()
            .and_then(|n| n.get("nodeId")?.as_str())
            .filter(|id| live.has(id))
            .map(str::to_owned);
        if let Some(id) = known {
            live.put_nodes(found.into_iter().take(1).collect());
            return Ok(Some(id));
        }
        match parent(devtools, &object).await? {
            Some(up) => object = up,
            None => return Ok(None),
        }
    }
    Ok(None)
}

/// Reads a node's children again, which sets its list of them.
async fn read_children(devtools: &DevTools, live: &mut Live, id: &str) -> Result<(), EngineError> {
    let children = devtools
        .call("Accessibility.getChildAXNodes", json!({ "id": id }))
        .await?;
    live.set_children(id, nodes(children));
    Ok(())
}

/// Puts every changed place in `live`. False if one cannot be placed, and then the
/// page must be read whole.
async fn patch(
    devtools: &DevTools,
    live: &mut Live,
    subtrees: Vec<String>,
    owners: Vec<String>,
) -> Result<bool, EngineError> {
    let mut touched = Vec::new();
    for object in subtrees {
        match put_subtree(devtools, live, object).await? {
            Some(root) => touched.push(root),
            None => return Ok(false),
        }
    }
    for object in owners {
        match put_owner(devtools, live, object).await? {
            Some(id) => touched.push(id),
            None => return Ok(false),
        }
    }
    // A link or button named by its text is renamed by a change inside it.
    let mut named = HashSet::new();
    for id in &touched {
        named.extend(live.named_above(id));
    }
    for backend in named {
        let partial = json!({ "backendNodeId": backend, "fetchRelatives": false });
        let found = nodes(
            devtools
                .call("Accessibility.getPartialAXTree", partial)
                .await?,
        );
        live.put_nodes(found.into_iter().take(1).collect());
    }
    for _ in 0..HOLE_ROUNDS {
        let holes = live.holes();
        if holes.is_empty() {
            live.prune();
            return Ok(true);
        }
        for id in holes {
            read_children(devtools, live, &id).await?;
        }
    }
    Ok(false)
}

impl AgentPage {
    /// The kept tree, brought up to date. `None` if the page must be read whole.
    pub(super) async fn update(&mut self, mut kept: Kept) -> Result<Option<Kept>, EngineError> {
        let devtools = self.devtools().await?;
        let (_, loader) = main_document(&devtools).await?;
        if loader != kept.loader {
            tracing::debug!("a new document. reading it whole");
            return Ok(None);
        }
        let most = most_places(kept.live.frame.nodes.len());
        let taken = take(&devtools, kept.context, most).await?;
        let changed = match taken {
            Taken::Nothing => false,
            Taken::Everything => return Ok(None),
            Taken::Places { subtrees, owners } => {
                let placed = patch(&devtools, &mut kept.live, subtrees, owners).await;
                let release = json!({ "objectGroup": WORLD });
                let _ = devtools.call("Runtime.releaseObjectGroup", release).await;
                if !placed? {
                    return Ok(None);
                }
                true
            }
        };
        if changed {
            kept.live.frame.draggable = super::read::draggable(&devtools)
                .await
                .into_iter()
                .collect();
            let frame = kept.live.frame.id.clone();
            kept.live.frame.hidden = super::read::hidden(&devtools, &frame)
                .await
                .into_iter()
                .collect();
        }
        Ok(Some(kept))
    }
}
