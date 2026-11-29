//! Whether a click at a point reaches its target, and if not, what covers it.
//!
//! Before a click, `DOM.getNodeForLocation` says which node is under the point, given
//! as a point on the document, so moved by the page's scroll. The
//! click goes ahead when that node is the target, sits inside it, or is a label for
//! it. Anything else covers the target, so the click fails with the covering node's
//! role, name and ref. The agent can then close the overlay, which is usually a dialog
//! or a banner, and try again. Before that, the click scrolls the target to the
//! middle of the view and checks once more, which clears sticky headers and bars.

use tandem_core::NodeRef;

/// How the node under the point relates to the target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Relation {
    /// It is the target.
    Same,
    /// It is a descendant of the target, such as the text inside a button.
    Inside,
    /// It is a `<label>` for the target, which forwards the click.
    LabelFor,
    /// It is some other node: an overlay, a sibling on top, or an ancestor because the
    /// target ignores pointer events.
    Elsewhere,
}

/// A node's role and name in the accessibility tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AxLabel {
    /// Accessibility role, such as `button` or `dialog`.
    pub role: String,
    /// Accessible name, possibly empty.
    pub name: String,
    /// The DOM node behind it, when the tree says.
    pub backend: Option<i64>,
}

/// What covers a target: the node to deal with before clicking again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Covering {
    /// Role of the covering node.
    pub by: String,
    /// Its accessible name, cut to [`MAX_NAME`] characters.
    pub name: String,
    /// Its DOM node, so the agent gets a ref to act on. `None` when the node says
    /// nothing about itself, since no snapshot would list it.
    pub backend: Option<i64>,
}

/// Longest covering name reported, in characters, so errors stay one short line.
pub(crate) const MAX_NAME: usize = 60;

/// Roles that say nothing about what a node is. A covering node with one of these is
/// reported by its nearest ancestor that has a better role.
const VAGUE_ROLES: &[&str] = &[
    "generic",
    "none",
    "presentation",
    "StaticText",
    "InlineTextBox",
    "LineBreak",
    "paragraph",
    "group",
    "image",
];

/// Roles of overlays an agent closes. One of these anywhere above the covering node is
/// what the agent needs to know about.
const DIALOG_ROLES: &[&str] = &["dialog", "alertdialog"];

/// Landmarks that often hold a banner or a floating panel, reported when there is no
/// dialog.
const LANDMARK_ROLES: &[&str] = &["banner", "region", "complementary", "contentinfo"];

/// Roles of the page itself, never worth naming as what covers a target.
const PAGE_ROLES: &[&str] = &["RootWebArea", "WebArea", "document", "main"];

/// Roles of the controls a covering dialog or banner lists, so the agent can close
/// it without a snapshot.
pub(crate) const WAYS_OUT: &[&str] = &["button", "link"];

/// Most controls listed for a covering node.
pub(crate) const MAX_CONTROLS: usize = 4;

/// Longest control name listed, in characters.
const MAX_CONTROL_NAME: usize = 40;

/// Whether a covering node of this role is a container whose controls are worth
/// listing, such as a dialog or a cookie banner.
pub(crate) fn holds_controls(role: &str) -> bool {
    DIALOG_ROLES.contains(&role) || LANDMARK_ROLES.contains(&role)
}

/// Snapshot lines for the controls inside a covering node, such as
/// `link "No thanks" [ref=e35]`. Controls without a ref or a name are left out.
pub(crate) fn control_lines(
    found: &[AxLabel],
    refer: impl Fn(i64) -> Option<NodeRef>,
) -> Vec<String> {
    found
        .iter()
        .filter(|c| !c.name.is_empty())
        .filter_map(|c| {
            let r = refer(c.backend?)?;
            let name: String = c.name.chars().take(MAX_CONTROL_NAME).collect();
            Some(format!("{} \"{name}\" [ref={r}]", c.role))
        })
        .take(MAX_CONTROLS)
        .collect()
}

/// Checks a hit test. `chain` holds the role and name of the node under the point,
/// then each of its ancestors, nearest first. `dialogs` are the dialogs open on the
/// page. When the node on top says nothing about itself, such as a modal's backdrop,
/// the open dialog is what the agent must close.
pub(crate) fn check(
    relation: Relation,
    chain: &[AxLabel],
    dialogs: &[AxLabel],
) -> Result<(), Covering> {
    match relation {
        Relation::Same | Relation::Inside | Relation::LabelFor => Ok(()),
        Relation::Elsewhere => Err(covering(chain, dialogs)),
    }
}

/// Whether the covering node needs the page's dialogs to explain it.
pub(crate) fn is_vague(chain: &[AxLabel]) -> bool {
    !chain.iter().any(|n| {
        DIALOG_ROLES.contains(&n.role.as_str())
            || LANDMARK_ROLES.contains(&n.role.as_str())
            || specific(n)
    })
}

fn specific(n: &AxLabel) -> bool {
    !VAGUE_ROLES.contains(&n.role.as_str()) && !PAGE_ROLES.contains(&n.role.as_str())
}

/// The node to report as covering, from the chain under the point.
fn covering(chain: &[AxLabel], dialogs: &[AxLabel]) -> Covering {
    let dialog = chain
        .iter()
        .find(|n| DIALOG_ROLES.contains(&n.role.as_str()));
    let landmark = chain
        .iter()
        .find(|n| LANDMARK_ROLES.contains(&n.role.as_str()));
    let named = chain.iter().find(|n| specific(n));
    let pick = dialog
        .or(landmark)
        .or(named)
        .or(dialogs.first())
        .or(chain.first());
    match pick {
        Some(n) => Covering {
            by: n.role.clone(),
            name: n.name.chars().take(MAX_NAME).collect(),
            backend: n.backend.filter(|_| !is_vague(std::slice::from_ref(n))),
        },
        None => Covering {
            by: "generic".to_owned(),
            name: String::new(),
            backend: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(role: &str, name: &str) -> AxLabel {
        AxLabel {
            role: role.to_owned(),
            name: name.to_owned(),
            backend: None,
        }
    }

    #[test]
    fn the_target_its_children_and_its_label_take_the_click() {
        for r in [Relation::Same, Relation::Inside, Relation::LabelFor] {
            assert_eq!(check(r, &[], &[]), Ok(()));
        }
    }

    #[test]
    fn a_dialog_above_the_hit_node_is_named() {
        let chain = [
            n("StaticText", "We use cookies"),
            n("generic", ""),
            n("dialog", "Cookie preferences"),
            n("RootWebArea", "Shop"),
        ];
        let err = check(Relation::Elsewhere, &chain, &[]);
        assert_eq!(
            err,
            Err(Covering {
                by: "dialog".into(),
                name: "Cookie preferences".into(),
                backend: None,
            })
        );
    }

    #[test]
    fn a_dialog_wins_over_a_nearer_landmark() {
        let chain = [n("region", "Promo"), n("alertdialog", "Session ending")];
        let err = check(Relation::Elsewhere, &chain, &[]).err();
        assert_eq!(err.map(|c| c.by), Some("alertdialog".into()));
    }

    #[test]
    fn a_banner_is_named_when_there_is_no_dialog() {
        let chain = [n("button", "Accept"), n("banner", "Cookies")];
        let err = check(Relation::Elsewhere, &chain, &[]).err();
        assert_eq!(err.map(|c| c.by), Some("banner".into()));
    }

    #[test]
    fn otherwise_the_nearest_specific_role_is_named() {
        let chain = [n("generic", ""), n("button", "Chat with us"), n("main", "")];
        let err = check(Relation::Elsewhere, &chain, &[]);
        assert_eq!(
            err,
            Err(Covering {
                by: "button".into(),
                name: "Chat with us".into(),
                backend: None,
            })
        );
    }

    #[test]
    fn vague_chains_fall_back_to_the_hit_node_or_generic() {
        let err = check(
            Relation::Elsewhere,
            &[n("generic", "x"), n("none", "")],
            &[],
        );
        assert_eq!(err.err().map(|c| c.name), Some("x".into()));
        let err = check(Relation::Elsewhere, &[], &[]);
        assert_eq!(err.err().map(|c| c.by), Some("generic".into()));
    }

    #[test]
    fn a_backdrop_is_reported_as_the_open_dialog() {
        let chain = [n("generic", ""), n("RootWebArea", "The Daily Tide")];
        assert!(is_vague(&chain));
        let dialogs = [n("dialog", "Cookie consent")];
        let err = check(Relation::Elsewhere, &chain, &dialogs);
        assert_eq!(
            err,
            Err(Covering {
                by: "dialog".into(),
                name: "Cookie consent".into(),
                backend: None,
            })
        );
        assert!(!is_vague(&[n("button", "Chat")]));
    }

    #[test]
    fn the_covering_node_comes_with_its_node_unless_it_is_vague() {
        let at = |role: &str, backend: i64| AxLabel {
            backend: Some(backend),
            ..n(role, "")
        };
        let chain = [at("generic", 1), at("dialog", 2)];
        let err = check(Relation::Elsewhere, &chain, &[]).err();
        assert_eq!(err.and_then(|c| c.backend), Some(2));
        let chain = [at("generic", 1), at("RootWebArea", 3)];
        let err = check(Relation::Elsewhere, &chain, &[]).err();
        assert_eq!(err.and_then(|c| c.backend), None);
    }

    #[test]
    fn a_covering_dialog_lists_its_ways_out() {
        let at = |role: &str, name: &str, backend: Option<i64>| AxLabel {
            backend,
            ..n(role, name)
        };
        let found = [
            at("button", "Claim my prize", Some(33)),
            at("button", "", Some(34)),
            at("link", "No thanks", Some(35)),
            at("link", "Gone", None),
        ];
        let lines = control_lines(&found, |b| Some(NodeRef(format!("e{b}"))));
        assert_eq!(
            lines,
            [
                "button \"Claim my prize\" [ref=e33]",
                "link \"No thanks\" [ref=e35]"
            ]
        );
        let many = vec![at("button", "Go", Some(1)); 9];
        assert_eq!(
            control_lines(&many, |_| Some("e1".into())).len(),
            MAX_CONTROLS
        );
        assert!(holds_controls("dialog") && holds_controls("banner"));
        assert!(!holds_controls("button"));
    }

    #[test]
    fn long_names_are_cut() {
        let long = "é".repeat(200);
        let err = check(Relation::Elsewhere, &[n("dialog", &long)], &[]).err();
        assert_eq!(err.map(|c| c.name.chars().count()), Some(MAX_NAME));
    }
}
