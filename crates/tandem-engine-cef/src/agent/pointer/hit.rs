//! What covers a click's target, named so the agent can deal with it.
//!
//! Before a click, `reply::HIT_FN` finds the element on top at the point. The click
//! goes ahead when that is the target, sits inside it, or is a label for it. Anything
//! else covers the target, so the click fails with the covering node's role and name.
//! The agent can then close the overlay, which is usually a dialog or a banner, and
//! try again.

/// A node's role and name in the accessibility tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AxLabel {
    /// Accessibility role, such as `button` or `dialog`.
    pub role: String,
    /// Accessible name, possibly empty.
    pub name: String,
}

/// What covers a target: the node to deal with before clicking again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Covering {
    /// Role of the covering node.
    pub by: String,
    /// Its accessible name, cut to [`MAX_NAME`] characters.
    pub name: String,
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

/// Roles a click acts on, for naming what a click at a point would press.
const CLICKABLE_ROLES: &[&str] = &[
    "button",
    "link",
    "menuitem",
    "menuitemradio",
    "menuitemcheckbox",
    "tab",
    "checkbox",
    "radio",
    "switch",
    "option",
];

/// The nearest node a click acts on in `chain`, from the hit node up to the page.
pub(crate) fn clickable(chain: &[AxLabel]) -> Option<&AxLabel> {
    chain
        .iter()
        .take_while(|n| !PAGE_ROLES.contains(&n.role.as_str()))
        .find(|n| CLICKABLE_ROLES.contains(&n.role.as_str()))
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

/// Whether the node on top is the target drawn again: the nearest node with a
/// specific role has the target's role and name. A virtual list or a re-render can
/// swap the target for a copy between aiming and clicking, and a click there reaches
/// that copy, the control the agent meant.
pub(crate) fn is_redrawn(chain: &[AxLabel], role: &str, name: &str) -> bool {
    !name.is_empty()
        && chain
            .iter()
            .find(|n| specific(n))
            .is_some_and(|n| n.role == role && n.name == name)
}

/// The node to report as covering. `chain` holds the role and name of the node on top,
/// then each of its ancestors, nearest first. `dialogs` are the dialogs open on the
/// page. When the node on top says nothing about itself, such as a modal's backdrop,
/// the open dialog is what the agent must close.
pub(crate) fn covering(chain: &[AxLabel], dialogs: &[AxLabel]) -> Covering {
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
        },
        None => Covering {
            by: "generic".to_owned(),
            name: String::new(),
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
        }
    }

    #[test]
    fn a_click_at_a_point_presses_the_nearest_control() {
        let chain = [
            n("StaticText", "Send"),
            n("generic", ""),
            n("button", "Send"),
            n("form", ""),
            n("RootWebArea", "Mail"),
        ];
        assert_eq!(clickable(&chain), Some(&n("button", "Send")));
        let canvas = [n("canvas", ""), n("main", ""), n("link", "Home")];
        assert_eq!(
            clickable(&canvas),
            None,
            "the page's own landmarks end the climb"
        );
        assert_eq!(clickable(&[]), None);
    }

    #[test]
    fn a_dialog_above_the_hit_node_is_named() {
        let chain = [
            n("StaticText", "We use cookies"),
            n("generic", ""),
            n("dialog", "Cookie preferences"),
            n("RootWebArea", "Shop"),
        ];
        let err = covering(&chain, &[]);
        assert_eq!(
            err,
            Covering {
                by: "dialog".into(),
                name: "Cookie preferences".into()
            }
        );
    }

    #[test]
    fn a_dialog_wins_over_a_nearer_landmark() {
        let chain = [n("region", "Promo"), n("alertdialog", "Session ending")];
        let err = covering(&chain, &[]);
        assert_eq!(Some(err).map(|c| c.by), Some("alertdialog".into()));
    }

    #[test]
    fn a_banner_is_named_when_there_is_no_dialog() {
        let chain = [n("button", "Accept"), n("banner", "Cookies")];
        let err = covering(&chain, &[]);
        assert_eq!(Some(err).map(|c| c.by), Some("banner".into()));
    }

    #[test]
    fn otherwise_the_nearest_specific_role_is_named() {
        let chain = [n("generic", ""), n("button", "Chat with us"), n("main", "")];
        let err = covering(&chain, &[]);
        assert_eq!(
            err,
            Covering {
                by: "button".into(),
                name: "Chat with us".into()
            }
        );
    }

    #[test]
    fn vague_chains_fall_back_to_the_hit_node_or_generic() {
        let err = covering(&[n("generic", "x"), n("none", "")], &[]);
        assert_eq!(Some(err).map(|c| c.name), Some("x".into()));
        let err = covering(&[], &[]);
        assert_eq!(Some(err).map(|c| c.by), Some("generic".into()));
    }

    #[test]
    fn a_backdrop_is_reported_as_the_open_dialog() {
        let chain = [n("generic", ""), n("RootWebArea", "The Daily Tide")];
        assert!(is_vague(&chain));
        let dialogs = [n("dialog", "Cookie consent")];
        let err = covering(&chain, &dialogs);
        assert_eq!(
            err,
            Covering {
                by: "dialog".into(),
                name: "Cookie consent".into()
            }
        );
        assert!(!is_vague(&[n("button", "Chat")]));
    }

    #[test]
    fn a_copy_of_the_target_is_not_covering_it() {
        let chain = [
            n("StaticText", "Flag"),
            n("button", "Flag order A-4721"),
            n("row", "A-4721"),
        ];
        assert!(is_redrawn(&chain, "button", "Flag order A-4721"));
        assert!(!is_redrawn(&chain, "button", "Flag order A-4722"));
        assert!(!is_redrawn(&chain, "link", "Flag order A-4721"));
        assert!(!is_redrawn(&[n("button", "")], "button", ""));
        let modal = [n("button", "Close"), n("dialog", "Offer")];
        assert!(!is_redrawn(&modal, "button", "Flag order A-4721"));
    }

    #[test]
    fn long_names_are_cut() {
        let long = "é".repeat(200);
        let err = covering(&[n("dialog", &long)], &[]);
        assert_eq!(Some(err).map(|c| c.name.chars().count()), Some(MAX_NAME));
    }
}
