//! Outlines: the first look at a page too big to show whole.

use tandem_core::{SnapshotMode, SnapshotOptions};

use super::refs::Refs;
use super::*;

/// A page of regions nested by `shape`, such as `[3, 30]` for three regions of 30
/// links each. Leaves are links.
fn sections(shape: &[u32]) -> (Read, Refs) {
    fn add(nodes: &mut Vec<serde_json::Value>, id: u32, parent: u32, shape: &[u32]) {
        let (role, name) = if shape.is_empty() {
            ("link", format!("setting {id}"))
        } else {
            ("region", format!("part {id}"))
        };
        let kids: Vec<u32> = match shape.first() {
            Some(&n) => (1..=n).map(|i| id * 100 + i).collect(),
            None => Vec::new(),
        };
        nodes.push(serde_json::json!({
            "nodeId": id.to_string(), "backendDOMNodeId": id, "parentId": parent.to_string(),
            "role": { "value": role }, "name": { "value": name },
            "childIds": kids.iter().map(u32::to_string).collect::<Vec<_>>(),
        }));
        for kid in kids {
            add(nodes, kid, id, &shape[1..]);
        }
    }
    let tops: Vec<u32> = (1..=shape[0]).map(|i| i * 10).collect();
    let mut nodes = vec![serde_json::json!({
        "nodeId": "1", "backendDOMNodeId": 1, "role": { "value": "RootWebArea" },
        "name": { "value": "Reference" },
        "childIds": tops.iter().map(u32::to_string).collect::<Vec<_>>(),
    })];
    for top in tops {
        add(&mut nodes, top, 1, &shape[1..]);
    }
    let raw = RawPage {
        url: "https://docs.test/".into(),
        frames: vec![RawFrame {
            id: "main".into(),
            nodes,
            ..RawFrame::default()
        }],
    };
    let mut refs = Refs::default();
    let read = read(raw, &mut refs);
    (read, refs)
}

#[test]
fn a_page_too_big_for_its_first_look_shows_an_outline() {
    let (read, refs) = sections(&[3, 30]);
    let small = SnapshotOptions {
        max_bytes: Some(1024),
        ..SnapshotOptions::default()
    };
    let outlined = read.snapshot(&refs, &small).unwrap();
    assert!(outlined.truncated);
    assert_eq!(
        outlined.text,
        "page too big to show whole: 93 lines, so this is its outline. Pass ref to read a \
         part, or query.\n- region \"part 10\" [ref=e10]:\n  - … 30 inside\n- region \
         \"part 20\" [ref=e20]:\n  - … 30 inside\n- region \"part 30\" [ref=e30]:\n  \
         - … 30 inside\n"
    );
    assert_eq!(outlined.nodes.len(), 3, "nodes stay whole for code");
    assert_eq!(outlined.nodes[0].children.len(), 30);

    // A cap the agent set cuts full mode instead.
    let cut = SnapshotOptions {
        mode: SnapshotMode::Full,
        ..small
    };
    assert!(
        read.snapshot(&refs, &cut)
            .unwrap()
            .text
            .contains("… cut at 1 KB")
    );

    let whole = read.snapshot(&refs, &SnapshotOptions::default()).unwrap();
    assert!(!whole.truncated && whole.text.contains("setting 3030"));
}

#[test]
fn a_full_snapshot_too_big_to_show_is_an_outline_too() {
    let (read, refs) = sections(&[3, 20, 20]);
    let full = SnapshotOptions {
        mode: SnapshotMode::Full,
        ..SnapshotOptions::default()
    };
    let outlined = read.snapshot(&refs, &full).unwrap();
    assert!(outlined.truncated);
    assert!(
        outlined
            .text
            .starts_with("page too big to show whole: 1,263 lines"),
        "{}",
        outlined.text
    );
    assert!(
        outlined.text.contains("    - … 20 inside\n"),
        "{}",
        outlined.text
    );
}
