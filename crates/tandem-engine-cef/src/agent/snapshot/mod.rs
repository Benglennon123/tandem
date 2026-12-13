//! Snapshots from Chromium's own accessibility tree. Pure: raw nodes in, text out.
//!
//! The CEF side fetches `Accessibility.getFullAXTree` for each frame into a
//! [`RawPage`]. [`read`] turns it into one tree of [`Item`]s, with frames inlined and
//! a ref on every node, and [`Read::snapshot`] picks what to show and renders it.
//! [`diff::diff`] says what changed between two renders, for an action's result.
//!
//! Tested on trees captured from the benchmark's fixture pages, in
//! `tests/fixtures/ax/`.

mod ax;
pub(crate) mod baseline;
mod cells;
mod cover;
pub(crate) mod diff;
pub(crate) mod live;
mod near;
pub(crate) mod node;
mod record;
pub(crate) mod refs;
mod text;
mod view;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tandem_core::{NodeRef, Snapshot, SnapshotMode, SnapshotNode, SnapshotOptions};
use tandem_engine::EngineError;

use self::node::Frame;
use self::refs::Refs;

/// Every frame's raw tree. The main frame comes first.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct RawPage {
    /// The main frame's URL.
    pub(crate) url: String,
    /// One entry per frame.
    pub(crate) frames: Vec<RawFrame>,
}

/// One frame's `getFullAXTree` nodes.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct RawFrame {
    /// The frame's DevTools ID.
    pub(crate) id: String,
    /// `backendDOMNodeId` of the `iframe` element that holds it. `None` for the main
    /// frame.
    pub(crate) owner: Option<i64>,
    /// The child session the frame was read through, if it runs in another process.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session: Option<String>,
    /// The session `owner` belongs to: the parent frame's. Node IDs are only unique
    /// within one renderer process.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) owner_session: Option<String>,
    /// The nodes, as DevTools sent them.
    pub(crate) nodes: Vec<Value>,
    /// `backendDOMNodeId`s of its `draggable` elements. The accessibility tree ignores
    /// them, so without this a drag source has no ref.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) draggable: Vec<i64>,
    /// `backendDOMNodeId`s of the elements whose text a person cannot see. A snapshot
    /// keeps only the controls inside them, so a page cannot hide instructions for the
    /// agent in its text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) hidden: Vec<i64>,
}

/// Lists the page's `draggable` elements, at most 200, for [`RawFrame::draggable`].
pub(crate) const DRAGGABLE_EXPR: &str =
    "Array.from(document.querySelectorAll('[draggable=true]')).slice(0, 200)";

/// Lists the elements whose text a person cannot see, for [`RawFrame::hidden`]. Runs in
/// an isolated world, where the page cannot change what it sees.
pub(crate) const HIDDEN_EXPR: &str = include_str!("hidden.js");

/// The object IDs of an array's elements, from a `Runtime.getProperties` result.
pub(crate) fn element_objects(reply: &Value) -> Vec<String> {
    let Some(props) = reply.get("result").and_then(Value::as_array) else {
        return Vec::new();
    };
    props
        .iter()
        .filter(|p| {
            p.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| n.parse::<u32>().is_ok())
        })
        .filter_map(|p| p.pointer("/value/objectId")?.as_str().map(str::to_owned))
        .collect()
}

/// One node on its way into a snapshot.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Item {
    pub(crate) role: String,
    pub(crate) name: String,
    pub(crate) value: Option<String>,
    pub(crate) url: Option<String>,
    /// A dropdown `<select>`'s options, by label. Its option nodes keep their refs but
    /// get no lines.
    pub(crate) options: Vec<String>,
    pub(crate) states: Vec<String>,
    pub(crate) node_ref: Option<NodeRef>,
    /// An agent can act on it.
    pub(crate) actionable: bool,
    /// A row whose children are its cells, which its name already says.
    pub(crate) cells: bool,
    /// Text just before a control whose role and name repeat, in interactive mode.
    pub(crate) near: Option<String>,
    /// Text from a paragraph of its own, never joined to the text around it.
    pub(crate) block: bool,
    pub(crate) children: Vec<Item>,
}

impl Item {
    pub(crate) fn text(text: String) -> Self {
        Self {
            role: "text".to_owned(),
            name: text,
            ..Self::default()
        }
    }

    pub(crate) fn is_text(&self) -> bool {
        self.role == "text"
    }

    fn node(&self) -> SnapshotNode {
        SnapshotNode {
            node_ref: self.node_ref.clone(),
            role: self.role.clone(),
            name: self.name.clone(),
            states: self.states.clone(),
            value: self.value.clone(),
            url: self.url.clone(),
            options: self.options.clone(),
            children: self.children.iter().map(Item::node).collect(),
        }
    }
}

/// A node with a ref, as it is on the page now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) node_ref: NodeRef,
    pub(crate) role: String,
    pub(crate) name: String,
    /// The frame's DevTools ID.
    pub(crate) frame: String,
    /// The frame's child session, if it runs in another process.
    pub(crate) session: Option<String>,
    pub(crate) backend: i64,
}

/// A page, read.
#[derive(Debug, Clone, Default)]
pub(crate) struct Read {
    items: Vec<Item>,
    /// Every node with a ref.
    pub(crate) entries: Vec<Entry>,
    /// The page's URL, which link URLs are shown relative to.
    page: Option<url::Url>,
    /// The page's URL, with its fragment, which a route in an app may change alone.
    pub(crate) url: Option<String>,
}

/// Reads a page's raw trees. New refs are noted in `refs`.
#[cfg(test)]
pub(crate) fn read(raw: RawPage, refs: &mut Refs) -> Read {
    let frames: Vec<Frame> = raw.frames.into_iter().map(Frame::parse).collect();
    read_frames(&raw.url, &frames.iter().collect::<Vec<_>>(), refs)
}

/// Reads a page's parsed frames, main frame first. New refs are noted in `refs`.
pub(crate) fn read_frames(url: &str, frames: &[&Frame], refs: &mut Refs) -> Read {
    let (items, entries) = ax::build(frames, refs);
    let items = cells::place(items);
    let page = url::Url::parse(url).ok().filter(|u| u.origin().is_tuple());
    Read {
        items,
        entries,
        page,
        url: (!url.is_empty()).then(|| url.to_owned()),
    }
}

impl Read {
    /// A page of these items, for tests.
    #[cfg(test)]
    pub(crate) fn of_items(url: &str, items: Vec<Item>) -> Self {
        Self {
            items,
            url: Some(url.to_owned()),
            ..Self::default()
        }
    }

    /// The whole page in `mode`, line by line, for diffs.
    pub(crate) fn lines(&self, mode: SnapshotMode) -> Vec<String> {
        let items = view::collapse(view::mode(self.items.clone(), mode));
        text::lines(&items, self.page.as_ref())
    }

    /// Every node in `mode`, with no list cut short and no cap, for polling.
    pub(crate) fn all_nodes(&self, mode: SnapshotMode) -> Vec<SnapshotNode> {
        view::mode(self.items.clone(), mode)
            .iter()
            .map(Item::node)
            .collect()
    }

    /// What `options` asks for.
    pub(crate) fn snapshot(
        &self,
        refs: &Refs,
        options: &SnapshotOptions,
    ) -> Result<Snapshot, EngineError> {
        let mut note = None;
        let base = match &options.root {
            Some(root) => {
                let located = refs.locate(&self.entries, root)?;
                note = located.note;
                Some(
                    view::subtree(&self.items, &located.node_ref)
                        .ok_or_else(|| EngineError::StaleRef(root.clone()))?,
                )
            }
            None => None,
        };
        let pick = |mode: SnapshotMode| match &base {
            Some(item) => {
                // The root stays, even when the mode would leave it out.
                let mut kept = item.clone();
                kept.children = view::mode(item.children.clone(), mode);
                vec![kept]
            }
            None => view::mode(self.items.clone(), mode),
        };
        let query = options
            .query
            .as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty());
        let mut items = pick(options.mode);
        if let Some(q) = query {
            items = view::query(items, q);
            // A query looks for text too, which interactive mode leaves out.
            if items.is_empty() && options.mode == SnapshotMode::Interactive {
                items = view::query(pick(SnapshotMode::Full), q);
            }
        }
        // Code mode filters nodes in code, so they keep every row. Only the text, which
        // goes to the model as it is, cuts long lists short.
        let nodes = items.iter().map(Item::node).collect();
        let items = view::collapse(items);
        let mut lines = text::lines(&items, self.page.as_ref());
        // Too big, a first look is an outline, since a cut shows only the top of the
        // page and costs the most. Full mode cuts instead when the agent set a cap.
        let outlined = query.is_none()
            && (options.mode == SnapshotMode::Interactive || options.max_bytes.is_none())
            && text::bytes(&lines) > options.max_bytes();
        if outlined {
            lines = self.outline(&items, lines.len(), options.max_bytes());
        }
        if let Some(q) = query.filter(|_| items.is_empty()) {
            lines.push(format!("nothing matches \"{q}\". Try a shorter query."));
        }
        if let Some(note) = note {
            lines.insert(0, note);
        }
        let (text, cut) = text::capped(&lines, options.max_bytes());
        Ok(Snapshot {
            text,
            nodes,
            truncated: cut || outlined,
        })
    }
}

impl Read {
    /// A first look at a page too big to show whole: as many levels as fit in
    /// [`OUTLINE_BYTES`], under a line that says so. The cut text if none fit.
    fn outline(&self, items: &[Item], total: usize, max_bytes: usize) -> Vec<String> {
        let cap = max_bytes.min(OUTLINE_BYTES);
        for depth in (0..view::depth(items).saturating_sub(1)).rev() {
            let lines = text::lines(&view::outline(items, depth), self.page.as_ref());
            if text::bytes(&lines) <= cap {
                let mut out = vec![format!(
                    "page too big to show whole: {} lines, so this is its outline. Pass ref \
                     to read a part, or query.",
                    view::thousands(total)
                )];
                out.extend(lines);
                return out;
            }
        }
        text::lines(items, self.page.as_ref())
    }
}

/// Most bytes of an outline, so a big page's first look stays small.
const OUTLINE_BYTES: usize = 8 * 1024;

/// The frames in a `Page.getFrameTree` result, main frame first: ID, URL, and
/// whether it has a parent.
pub(crate) fn frames(tree: &Value) -> Vec<(String, String, bool)> {
    let mut out = Vec::new();
    if let Some(root) = tree.get("frameTree") {
        walk_frames(root, false, &mut out);
    }
    out
}

fn walk_frames(node: &Value, child: bool, out: &mut Vec<(String, String, bool)>) {
    let text = |key: &str| {
        node.get("frame")
            .and_then(|f| f.get(key))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    // A fragment is part of where an app is, as in `#/inbox`.
    out.push((text("id"), text("url") + &text("urlFragment"), child));
    for kid in node
        .get("childFrames")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        walk_frames(kid, true, out);
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_blocks;
#[cfg(test)]
mod tests_outline;
