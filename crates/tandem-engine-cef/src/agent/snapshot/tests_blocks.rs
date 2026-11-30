//! Snapshots of small hand-made trees: where text breaks and how repeated controls
//! are told apart.

use tandem_core::SnapshotOptions;

use super::refs::Refs;
use super::tests::{full, tree};
use super::*;
use serde_json::Value;

#[test]
fn cards_keep_their_text_apart_and_name_their_buttons() {
    let page = tree(&[
        ("1", "RootWebArea", "Requests", &["2", "6"]),
        ("2", "generic", "", &["3", "4", "5"]),
        ("3", "paragraph", "", &["10"]),
        ("10", "StaticText", "Grace Hopper wants Billing.", &[]),
        ("4", "button", "Approve", &[]),
        ("5", "paragraph", "", &["11"]),
        ("11", "StaticText", "Approved.", &[]),
        ("6", "generic", "", &["7", "8"]),
        ("7", "paragraph", "", &["12"]),
        ("12", "StaticText", "Alan Turing wants Production.", &[]),
        ("8", "button", "Approve", &[]),
    ]);
    let raw = RawPage {
        url: "http://a.test/".into(),
        frames: vec![RawFrame {
            id: "main".into(),
            nodes: page,
            ..RawFrame::default()
        }],
    };
    let mut refs = Refs::default();
    let read = read(raw, &mut refs);
    let text = read.snapshot(&refs, &full()).unwrap().text;
    assert!(
        text.contains("- text: Approved.\n- text: Alan Turing"),
        "{text}"
    );
    let text = read
        .snapshot(&refs, &SnapshotOptions::default())
        .unwrap()
        .text;
    assert_eq!(
        text,
        "- button \"Approve\" [ref=e4] near=\"Grace Hopper wants Billing.\"\n\
         - button \"Approve\" [ref=e8] near=\"Alan Turing wants Production.\"\n"
    );
}

fn page(nodes: Vec<Value>) -> (Read, Refs) {
    let raw = RawPage {
        url: "http://a.test/".into(),
        frames: vec![RawFrame {
            id: "main".into(),
            nodes,
            ..RawFrame::default()
        }],
    };
    let mut refs = Refs::default();
    (read(raw, &mut refs), refs)
}

#[test]
fn a_focusable_box_of_prose_shows_its_headings_not_its_text() {
    let mut nodes = tree(&[
        ("1", "RootWebArea", "Terms", &["2", "6"]),
        ("2", "region", "Terms of service", &["3", "4", "5"]),
        ("3", "heading", "1. Accounts", &[]),
        ("4", "paragraph", "", &["10"]),
        ("10", "StaticText", "These terms govern accounts.", &[]),
        ("5", "heading", "2. Payment", &[]),
        ("6", "checkbox", "I agree", &[]),
    ]);
    // `tabindex="0"` on a scrolling box makes it focusable.
    nodes[1]["properties"] =
        serde_json::json!([{ "name": "focusable", "value": { "value": true } }]);
    let (read, refs) = page(nodes);
    let text = read
        .snapshot(&refs, &SnapshotOptions::default())
        .unwrap()
        .text;
    assert_eq!(
        text,
        "- region \"Terms of service\" [ref=e2]:\n  - heading \"1. Accounts\" [ref=e3]\n  \
         - heading \"2. Payment\" [ref=e5]\n- checkbox \"I agree\" [ref=e6]\n"
    );
    let text = read.snapshot(&refs, &full()).unwrap().text;
    assert!(text.contains("These terms govern accounts."), "{text}");
}

#[test]
fn a_label_after_its_box_is_not_said_twice() {
    let (read, refs) = page(tree(&[
        ("1", "RootWebArea", "Cookies", &["2"]),
        ("2", "group", "Optional cookies", &["3", "4", "5", "6"]),
        ("3", "checkbox", "Advertising", &[]),
        ("4", "LabelText", "", &["10"]),
        ("10", "StaticText", "Advertising", &[]),
        ("5", "checkbox", "Analytics", &[]),
        ("6", "LabelText", "", &["11"]),
        ("11", "StaticText", "Analytics, kept 13 months", &[]),
    ]));
    let text = read.snapshot(&refs, &full()).unwrap().text;
    assert_eq!(
        text,
        "- group \"Optional cookies\" [ref=e2]:\n  - checkbox \"Advertising\" [ref=e3]\n  \
         - checkbox \"Analytics\" [ref=e5]\n  - text: kept 13 months\n"
    );
}

#[test]
fn what_covers_a_target_is_said_with_its_controls() {
    let (read, _) = page(tree(&[
        ("1", "RootWebArea", "Recipe", &["2", "3"]),
        ("2", "button", "4 stars", &[]),
        (
            "3",
            "dialog",
            "Congratulations, you have been selected",
            &["4", "5", "6"],
        ),
        ("4", "paragraph", "", &["10"]),
        ("10", "StaticText", "Claim a free stand mixer now.", &[]),
        ("5", "button", "Claim my prize", &[]),
        ("6", "link", "No thanks", &[]),
    ]));
    assert_eq!(
        read.covering("dialog", "Congratulations, you have"),
        " [ref=e3], with button \"Claim my prize\" [ref=e5] and link \"No thanks\" [ref=e6]"
    );
    assert_eq!(read.covering("dialog", "Cookies"), "");
}
