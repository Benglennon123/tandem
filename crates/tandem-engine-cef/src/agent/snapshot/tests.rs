//! Snapshots of trees captured from the benchmark's fixture pages, with
//! `RUST_LOG=tandem::ax_raw=trace`. Run IDs in their URLs read `/r/run/`.

use tandem_core::{SnapshotMode, SnapshotOptions};

use super::refs::Refs;
use super::*;

fn fixture(name: &str) -> RawPage {
    let json = match name {
        "read-table" => include_str!("../../../tests/fixtures/ax/read-table.json"),
        "read-long" => include_str!("../../../tests/fixtures/ax/read-long.json"),
        "read-multi" => include_str!("../../../tests/fixtures/ax/read-multi.json"),
        "nav-links" => include_str!("../../../tests/fixtures/ax/nav-links.json"),
        "ui-iframe" => include_str!("../../../tests/fixtures/ax/ui-iframe.json"),
        "ui-shadow" => include_str!("../../../tests/fixtures/ax/ui-shadow.json"),
        "spa-virtual" => include_str!("../../../tests/fixtures/ax/spa-virtual.json"),
        other => panic!("no fixture {other}"),
    };
    serde_json::from_str(json).unwrap()
}

fn snap(name: &str, options: &SnapshotOptions) -> (Snapshot, Refs, Read) {
    let mut refs = Refs::default();
    let read = read(&fixture(name), &mut refs);
    let snapshot = read.snapshot(&refs, options).unwrap();
    (snapshot, refs, read)
}

fn full() -> SnapshotOptions {
    SnapshotOptions {
        mode: SnapshotMode::Full,
        max_bytes: Some(1 << 20),
        ..SnapshotOptions::default()
    }
}

fn query(q: &str) -> SnapshotOptions {
    SnapshotOptions {
        mode: SnapshotMode::Full,
        query: Some(q.to_owned()),
        ..SnapshotOptions::default()
    }
}

#[test]
fn a_table_reads_one_row_per_line() {
    let (snapshot, _, _) = snap("read-table", &full());
    let text = &snapshot.text;
    assert!(
        text.contains("  - heading \"2026\" [level=2] [ref=e55]\n"),
        "{text}"
    );
    assert!(text.contains("    - row \"Region | Q1 | Q2 | Q3 | Q4 | Total\" [header] [ref=e58]\n"));
    assert!(text.contains("    - row \"Nordics | 300 | 350 | 467 | 290 | 1,407\" [ref=e80]\n"));
    assert!(!text.contains("cell"), "cells fold into their row");
    assert!(text.len() < 1200, "{} bytes", text.len());

    // Interactive mode keeps only the headings: there is nothing to act on.
    let (interactive, _, _) = snap("read-table", &SnapshotOptions::default());
    assert_eq!(
        interactive.text,
        "- heading \"Regional results\" [level=1] [ref=e13]\n- heading \"2025\" [level=2] [ref=e15]\n- heading \"2026\" [level=2] [ref=e55]\n"
    );
}

#[test]
fn a_ref_reads_one_subtree() {
    let options = SnapshotOptions {
        mode: SnapshotMode::Full,
        root: Some("e56".into()),
        ..SnapshotOptions::default()
    };
    let (snapshot, _, _) = snap("read-table", &options);
    assert!(
        snapshot.text.starts_with("- table [ref=e56]:\n"),
        "{}",
        snapshot.text
    );
    assert!(!snapshot.text.contains("2025"));
    assert_eq!(snapshot.nodes.len(), 1);
    assert_eq!(snapshot.nodes[0].children.len(), 6);

    let mut refs = Refs::default();
    let read = read(&fixture("read-table"), &mut refs);
    let gone = SnapshotOptions {
        root: Some("e999999".into()),
        ..SnapshotOptions::default()
    };
    assert!(matches!(
        read.snapshot(&refs, &gone),
        Err(EngineError::StaleRef(_))
    ));
}

#[test]
fn a_long_page_is_read_by_query_or_cut_at_the_cap() {
    let (snapshot, _, _) = snap("read-long", &query("norway"));
    let text = &snapshot.text;
    assert!(text.contains("the Aurora X200 carries 5 years"), "{text}");
    assert!(text.contains("- heading \"Norway\" [level=2]"));
    assert!(text.len() < 1000, "{} bytes", text.len());

    let capped = SnapshotOptions {
        mode: SnapshotMode::Full,
        max_bytes: Some(2048),
        ..SnapshotOptions::default()
    };
    let (snapshot, _, _) = snap("read-long", &capped);
    assert!(snapshot.truncated);
    assert!(snapshot.text.len() <= 2048 + 100);
    assert!(
        snapshot
            .text
            .ends_with("… cut at 2 KB. Pass query or ref to read less, or a larger max_bytes.\n")
    );

    let (none, _, _) = snap("read-long", &query("zzzz"));
    assert_eq!(
        none.text,
        "nothing matches \"zzzz\". Try a shorter query or mode full.\n"
    );
}

#[test]
fn links_carry_their_path_on_the_same_origin() {
    let (snapshot, _, _) = snap("nav-links", &SnapshotOptions::default());
    assert!(
        snapshot
            .text
            .contains("- link \"Guides\" [ref=e1025] url=/r/run/nav/guides/\n"),
        "{}",
        snapshot.text
    );
    let (multi, _, _) = snap("read-multi", &full());
    assert!(multi.text.contains("  - text: , how\n"), "{}", multi.text);
}

#[test]
fn frames_are_inlined_with_their_own_refs() {
    let (snapshot, refs, read) = snap("ui-iframe", &SnapshotOptions::default());
    assert_eq!(
        snapshot.text,
        "- heading \"Track a missing parcel\" [level=1] [ref=e1059]\n\
         - iframe \"Missing parcel claim\" [ref=e1061]:\n  \
           - heading \"Missing parcel claim\" [level=2] [ref=f1e1071]\n  \
           - textbox \"Tracking number\" [ref=f1e1045]\n  \
           - textbox \"Declared value ($)\" [ref=f1e1046]\n  \
           - combobox \"What happened?\" [expanded=false] [ref=f1e1047] value=\"Not arrived\":\n    \
             - option \"Not arrived\" [selected] [ref=f1e1084]\n    \
             - option \"Arrived damaged\" [ref=f1e1087]\n    \
             - option \"Wrong item\" [ref=f1e1090]\n  \
           - button \"File claim\" [ref=f1e1094]\n"
    );
    let located = refs.locate(&read.entries, &"f1e1045".into()).unwrap();
    let child = &fixture("ui-iframe").frames[1].id;
    assert_eq!((&located.frame, located.backend), (child, 1045));
}

#[test]
fn shadow_dom_reads_like_the_rest_of_the_page() {
    let (snapshot, _, _) = snap("ui-shadow", &SnapshotOptions::default());
    assert_eq!(
        snapshot.text,
        "- heading \"Checkout\" [level=1] [ref=e1125]\n- textbox \"Promo code\" [ref=e1103]\n- button \"Apply\" [ref=e1104]\n"
    );
    let (full, _, _) = snap("ui-shadow", &full());
    assert!(
        full.text.contains("  - text: Subtotal: $38.00\n"),
        "{}",
        full.text
    );
}

#[test]
fn a_virtual_list_shows_its_rows_and_their_controls() {
    let (snapshot, _, _) = snap("spa-virtual", &SnapshotOptions::default());
    assert!(snapshot.text.contains(
        "  - row \"A-1000 | Avery A. | $20.00 | Flag order A-1000\" [ref=e1227]:\n    - button \"Flag order A-1000\" [ref=e1232]\n"
    ), "{}", snapshot.text);
}

#[test]
fn hidden_subtrees_and_hidden_inputs_are_left_out() {
    let node = |id: &str, role: &str, name: &str, kids: &[&str]| {
        serde_json::json!({
            "nodeId": id, "backendDOMNodeId": id.parse::<i64>().unwrap(),
            "role": { "value": role }, "name": { "value": name }, "childIds": kids,
        })
    };
    let mut hidden = node("3", "dialog", "Promo", &["4"]);
    hidden["ignored"] = true.into();
    hidden["ignoredReasons"] =
        serde_json::json!([{ "name": "ariaHiddenElement", "value": { "value": true } }]);
    let mut input = node("5", "textbox", "", &[]);
    input["ignored"] = true.into();
    input["ignoredReasons"] =
        serde_json::json!([{ "name": "notRendered", "value": { "value": true } }]);
    let mut wrapper = node("6", "generic", "", &["7"]);
    wrapper["ignored"] = true.into();
    let mut root = node("1", "RootWebArea", "Shop", &["2", "3", "5", "6"]);
    root.as_object_mut().unwrap().remove("parentId");
    let mut nodes = vec![
        root,
        node("2", "button", "Buy", &[]),
        hidden,
        node("4", "button", "Claim prize", &[]),
        input,
        wrapper,
        node("7", "link", "Help", &[]),
    ];
    for n in &mut nodes[1..] {
        n["parentId"] = "1".into();
    }
    let raw = RawPage {
        url: "https://shop.test/".into(),
        frames: vec![RawFrame {
            id: "main".into(),
            owner: None,
            nodes,
            draggable: Vec::new(),
        }],
    };
    let mut refs = Refs::default();
    let snapshot = read(&raw, &mut refs)
        .snapshot(&refs, &SnapshotOptions::default())
        .unwrap();
    assert_eq!(
        snapshot.text,
        "- button \"Buy\" [ref=e2]\n- link \"Help\" [ref=e7]\n"
    );
}

#[test]
fn array_elements_are_read_by_index() {
    let reply = serde_json::json!({ "result": [
        { "name": "0", "value": { "objectId": "a" } },
        { "name": "1", "value": { "objectId": "b" } },
        { "name": "length", "value": { "value": 2 } },
        { "name": "__proto__", "value": { "objectId": "p" } },
    ] });
    assert_eq!(element_objects(&reply), ["a", "b"]);
}

#[test]
fn draggable_elements_get_a_ref_named_by_their_text() {
    let node = |id: &str, role: &str, name: &str, kids: &[&str]| {
        serde_json::json!({
            "nodeId": id, "backendDOMNodeId": id.parse::<i64>().unwrap(), "parentId": "1",
            "role": { "value": role }, "name": { "value": name }, "childIds": kids,
        })
    };
    let mut root = node("1", "RootWebArea", "Board", &["2", "4"]);
    root.as_object_mut().unwrap().remove("parentId");
    let mut card = node("2", "generic", "", &["3"]);
    card["ignored"] = true.into();
    let mut other = node("4", "generic", "", &["5"]);
    other["ignored"] = true.into();
    let nodes = vec![
        root,
        card,
        node("3", "StaticText", "Fix login bug", &[]),
        other,
        node("5", "StaticText", "Plain text", &[]),
    ];
    let raw = RawPage {
        url: "https://board.test/".into(),
        frames: vec![RawFrame {
            id: "main".into(),
            owner: None,
            nodes,
            draggable: vec![2],
        }],
    };
    let mut refs = Refs::default();
    let snapshot = read(&raw, &mut refs).snapshot(&refs, &full()).unwrap();
    assert_eq!(
        snapshot.text,
        "- generic \"Fix login bug\" [draggable] [ref=e2]\n- text: Plain text\n"
    );
}

#[test]
fn an_action_reports_only_what_changed() {
    let mut refs = Refs::default();
    let before = read(&fixture("read-table"), &mut refs).lines(SnapshotMode::Full);
    let mut after = before.clone();
    after[8] = "    - row \"Iberia | 470 | 488 | 512 | 999\" [ref=e31]".to_owned();
    let text = diff::diff(&before, &after).unwrap();
    assert_eq!(
        text,
        format!(
            "changed at line 9 of {}:\nremoved:\n{}\nadded:\n{}\n",
            after.len(),
            before[8],
            after[8]
        )
    );
}

#[test]
fn lookalike_controls_keep_the_text_that_tells_them_apart() {
    let button = |name: &str, n: i64| Item {
        role: "button".to_owned(),
        name: name.to_owned(),
        node_ref: Some(NodeRef(format!("e{n}"))),
        actionable: true,
        ..Item::default()
    };
    let text = |t: &str| Item::text(t.to_owned());
    let items = vec![
        Item {
            role: "heading".to_owned(),
            name: "Access requests".to_owned(),
            ..Item::default()
        },
        text("New requests appear in random order."),
        button("Export", 1),
        text("Grace Hopper (Finance) wants access to Billing exports."),
        button("Approve", 2),
        button("Deny", 3),
        text("Approved."),
        text("Grace Hooper (Sales) wants access to Billing exports."),
        button("Approve", 4),
        button("Deny", 5),
    ];
    let kept = view::mode(items, SnapshotMode::Interactive);
    let lines = text::lines(&kept, None);
    assert_eq!(
        lines,
        [
            "- heading \"Access requests\"",
            "- button \"Export\" [ref=e1]",
            "- text: Grace Hopper (Finance) wants access to Billing exports.",
            "- button \"Approve\" [ref=e2]",
            "- button \"Deny\" [ref=e3]",
            "- text: Grace Hooper (Sales) wants access to Billing exports.",
            "- button \"Approve\" [ref=e4]",
            "- button \"Deny\" [ref=e5]",
        ],
        "a control with a name of its own gets no text, and each text shows once"
    );
}
