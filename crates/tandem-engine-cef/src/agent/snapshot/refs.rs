//! Refs: `e45` for a node in the page, `f2e45` for one in the page's second frame.
//!
//! The number is the node's `backendDOMNodeId`, which Chromium keeps for the node's
//! lifetime, so a ref stays good until its node goes. Frames are numbered the first
//! time a snapshot sees them, and keep their number for the tab's life.

use std::collections::HashMap;

use tandem_core::NodeRef;
use tandem_engine::EngineError;

use super::Entry;

/// One tab's frame numbers, and what each ref it handed out pointed to.
#[derive(Debug, Default)]
pub(crate) struct Refs {
    /// Frame IDs by number. 0 is the main frame.
    frames: Vec<String>,
    /// The role and name of every node a ref was given for.
    seen: HashMap<NodeRef, (String, String)>,
}

/// Where a ref points now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Located {
    /// The ref, or the one it moved to.
    pub(crate) node_ref: NodeRef,
    /// The frame that holds the node.
    pub(crate) frame: String,
    /// The node's `backendDOMNodeId`.
    pub(crate) backend: i64,
    /// Says so when the ref moved to another node.
    pub(crate) note: Option<String>,
    /// The node's accessibility role, such as `checkbox`.
    pub(crate) role: String,
}

impl Refs {
    /// The number of a frame. The main frame is always 0.
    pub(crate) fn frame_index(&mut self, frame: &str, main: bool) -> usize {
        if main {
            match self.frames.first_mut() {
                Some(first) => *first = frame.to_owned(),
                None => self.frames.push(frame.to_owned()),
            }
            return 0;
        }
        if let Some(i) = self.frames.iter().position(|f| f == frame) {
            return i;
        }
        if self.frames.is_empty() {
            self.frames.push(String::new());
        }
        self.frames.push(frame.to_owned());
        self.frames.len() - 1
    }

    /// The ref a node in `frame` has, if a snapshot has numbered that frame. An empty
    /// frame ID means the main frame.
    pub(crate) fn ref_in(&self, frame: &str, backend: i64) -> Option<NodeRef> {
        if frame.is_empty() {
            return Some(self.make(0, backend));
        }
        let i = self.frames.iter().position(|f| f == frame)?;
        Some(self.make(i, backend))
    }

    /// The ref of a node in frame number `frame`.
    pub(crate) fn make(&self, frame: usize, backend: i64) -> NodeRef {
        if frame == 0 {
            NodeRef(format!("e{backend}"))
        } else {
            NodeRef(format!("f{frame}e{backend}"))
        }
    }

    /// Notes what a ref points to, for when its node goes.
    pub(crate) fn remember(&mut self, node_ref: &NodeRef, role: &str, name: &str) {
        self.seen
            .insert(node_ref.clone(), (role.to_owned(), name.to_owned()));
    }

    /// Finds a ref among the nodes on the page now. A gone node fails with
    /// `StaleRef`, unless exactly one node has its role and name. Then the ref moves
    /// there, and the note says so.
    pub(crate) fn locate(
        &self,
        page: &[Entry],
        node_ref: &NodeRef,
    ) -> Result<Located, EngineError> {
        let stale = || EngineError::StaleRef(node_ref.clone());
        if parse(node_ref).is_none() {
            return Err(stale());
        }
        if let Some(entry) = page.iter().find(|e| e.node_ref == *node_ref) {
            return Ok(entry.located(None));
        }
        let (role, name) = self.seen.get(node_ref).ok_or_else(stale)?;
        if name.is_empty() {
            return Err(stale());
        }
        let mut same = page.iter().filter(|e| e.role == *role && e.name == *name);
        match (same.next(), same.next()) {
            (Some(entry), None) => {
                let note = format!(
                    "ref {node_ref} is gone. Used {}, the only {role} \"{name}\".",
                    entry.node_ref
                );
                Ok(entry.located(Some(note)))
            }
            _ => Err(stale()),
        }
    }
}

impl Entry {
    fn located(&self, note: Option<String>) -> Located {
        Located {
            node_ref: self.node_ref.clone(),
            frame: self.frame.clone(),
            backend: self.backend,
            note,
            role: self.role.clone(),
        }
    }
}

/// The frame number and `backendDOMNodeId` in a ref, if it is one.
pub(crate) fn parse(node_ref: &NodeRef) -> Option<(usize, i64)> {
    let s = node_ref.as_str();
    let (frame, rest) = match s.strip_prefix('f') {
        Some(rest) => {
            let (frame, node) = rest.split_once('e')?;
            (frame.parse().ok()?, node)
        }
        None => (0, s.strip_prefix('e')?),
    };
    Some((frame, rest.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(r: &str, role: &str, name: &str) -> Entry {
        let (_, backend) = parse(&NodeRef::from(r)).unwrap();
        Entry {
            node_ref: NodeRef::from(r),
            role: role.into(),
            name: name.into(),
            frame: "main".into(),
            backend,
        }
    }

    #[test]
    fn refs_name_the_frame_and_the_node() {
        let mut refs = Refs::default();
        assert_eq!(refs.frame_index("main", true), 0);
        assert_eq!(refs.frame_index("child", false), 1);
        assert_eq!(refs.ref_in("", 7), Some(NodeRef("e7".into())));
        assert_eq!(refs.ref_in("child", 7), Some(NodeRef("f1e7".into())));
        assert_eq!(refs.ref_in("unseen", 7), None);
        assert_eq!(refs.frame_index("other", false), 2);
        assert_eq!(refs.frame_index("child", false), 1);
        assert_eq!(refs.make(0, 45), NodeRef::from("e45"));
        assert_eq!(refs.make(2, 45), NodeRef::from("f2e45"));
        assert_eq!(parse(&NodeRef::from("f2e45")), Some((2, 45)));
        assert_eq!(parse(&NodeRef::from("e7")), Some((0, 7)));
        assert_eq!(parse(&NodeRef::from("x7")), None);
        assert_eq!(parse(&NodeRef::from("fe7")), None);
    }

    #[test]
    fn a_gone_ref_moves_only_to_a_single_match() {
        let mut refs = Refs::default();
        refs.remember(&NodeRef::from("e5"), "button", "Save");
        refs.remember(&NodeRef::from("e6"), "button", "Delete");
        let page = [
            entry("e40", "button", "Save"),
            entry("e41", "button", "Delete"),
            entry("e42", "button", "Delete"),
        ];
        let moved = refs.locate(&page, &NodeRef::from("e5")).unwrap();
        assert_eq!(moved.node_ref, NodeRef::from("e40"));
        assert_eq!(moved.backend, 40);
        assert_eq!(
            moved.note.as_deref(),
            Some("ref e5 is gone. Used e40, the only button \"Save\".")
        );
        // Two matches: no guessing.
        assert!(matches!(
            refs.locate(&page, &NodeRef::from("e6")),
            Err(EngineError::StaleRef(_))
        ));
        // Never seen, or still there.
        assert!(refs.locate(&page, &NodeRef::from("e9")).is_err());
        assert_eq!(
            refs.locate(&page, &NodeRef::from("e41")).unwrap().note,
            None
        );
    }
}
