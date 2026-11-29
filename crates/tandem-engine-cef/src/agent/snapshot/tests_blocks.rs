//! Snapshots of small hand-made trees: where text breaks and how repeated controls
//! are told apart.

use tandem_core::SnapshotOptions;

use super::refs::Refs;
use super::tests::{full, tree};
use super::*;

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
