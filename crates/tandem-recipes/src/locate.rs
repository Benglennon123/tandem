//! Finding one node again by what it is: its role, its name and the text around it.
//!
//! Refs die with their nodes, so a recipe never keeps them. It keeps a [`Locator`] and
//! finds the node on today's page with [`locate`]:
//!
//! 1. Nodes with the role.
//! 2. Of those, the ones whose name equals the locator's, ignoring case and spacing. If
//!    none does, the ones whose name contains it. Lookalike names never pass for each
//!    other while an exact match exists.
//! 3. With `near`, the ones closest to that text: the innermost row, group, form, dialog
//!    or other named node around them that contains it, or else the heading before them.
//! 4. Exactly one left is found. None or several is a [`Miss`], with what is there now.

use serde::{Deserialize, Serialize};
use tandem_core::SnapshotNode;

/// How many candidates a miss lists.
const CANDIDATES: usize = 5;
/// Longest context shown in a line.
const CONTEXT_CHARS: usize = 72;
/// The distance a heading before the node counts as, behind any node around it.
const HEADING_DISTANCE: usize = 1_000;

/// What to find: a role, a name and the text around it. At least a role or a name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Locator {
    /// The role, such as `button`, `link`, `textbox` or `combobox`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The accessible name, or a part of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Text of a node around it, such as a row, or of the heading before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<String>,
}

impl Locator {
    /// Whether it names enough to look for.
    ///
    /// # Errors
    /// A message when it has neither a role nor a name.
    pub fn check(&self) -> Result<(), String> {
        let blank = |s: &Option<String>| s.as_deref().is_none_or(|s| s.trim().is_empty());
        if blank(&self.role) && blank(&self.name) {
            return Err("give a role, a name or both".to_owned());
        }
        Ok(())
    }

    /// One line for messages, such as `button "Save" near "4014"`.
    #[must_use]
    pub fn describe(&self) -> String {
        let mut out = self.role.clone().unwrap_or_else(|| "node".to_owned());
        if let Some(name) = &self.name {
            out.push_str(&format!(" \"{name}\""));
        }
        if let Some(near) = &self.near {
            out.push_str(&format!(" near \"{near}\""));
        }
        out
    }
}

/// The one node a locator found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The node, without its children. Its ref is good on today's page.
    pub node: SnapshotNode,
    /// The node as one line, with its context, such as
    /// `button "Save" in row "#4014 | Kofi Mensah"`.
    pub line: String,
}

/// Why a locator found no single node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Miss {
    /// Nothing matches. `candidates` are the closest nodes of the role now on the page.
    Gone {
        /// Up to five lines.
        candidates: Vec<String>,
    },
    /// Several match equally well.
    Ambiguous {
        /// How many match.
        count: usize,
        /// Up to five of them.
        candidates: Vec<String>,
    },
}

impl Miss {
    /// The message a script sees, with the line the proving run matched if known.
    #[must_use]
    pub fn message(&self, locator: &Locator, seen: Option<&str>) -> String {
        let mut out = match self {
            Self::Gone { .. } => format!("target gone: no {}", locator.describe()),
            Self::Ambiguous { count, .. } => format!(
                "target ambiguous: {count} nodes match {}. Add near",
                locator.describe()
            ),
        };
        if let Some(seen) = seen {
            out.push_str(&format!(". When saved it was: {seen}"));
        }
        let candidates = match self {
            Self::Gone { candidates } | Self::Ambiguous { candidates, .. } => candidates,
        };
        if candidates.is_empty() {
            out.push_str(". Nothing like it is on the page now");
        } else {
            out.push_str(". Now on the page: ");
            out.push_str(&candidates.join("; "));
        }
        out
    }
}

/// One node with what surrounds it.
struct Flat {
    node: SnapshotNode,
    /// Named nodes around it, innermost first, as role and name.
    around: Vec<(String, String)>,
    /// The last heading before it in document order.
    heading: Option<String>,
}

impl Flat {
    fn line(&self) -> String {
        line(&self.node, self.around.first())
    }

    /// How close `near` is: 1 for the node right around it, more further out, then
    /// the heading before it.
    fn distance(&self, near: &str) -> Option<usize> {
        let near = norm(near);
        if let Some(at) = self
            .around
            .iter()
            .position(|(_, name)| norm(name).contains(&near))
        {
            return Some(at + 1);
        }
        self.heading
            .as_deref()
            .filter(|h| norm(h).contains(&near))
            .map(|_| HEADING_DISTANCE)
    }
}

/// A node as one line, with the named node around it.
fn line(node: &SnapshotNode, around: Option<&(String, String)>) -> String {
    let mut out = node.role.clone();
    if !node.name.is_empty() {
        out.push_str(&format!(" \"{}\"", node.name));
    }
    if let Some(r) = &node.node_ref {
        out.push_str(&format!(" [{r}]"));
    }
    if let Some((role, name)) = around {
        let name: String = name.chars().take(CONTEXT_CHARS).collect();
        out.push_str(&format!(" in {role} \"{name}\""));
    }
    out
}

/// Lowercase with runs of whitespace made one space.
fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn flatten(nodes: &[SnapshotNode]) -> Vec<Flat> {
    fn walk(
        node: &SnapshotNode,
        around: &mut Vec<(String, String)>,
        heading: &mut Option<String>,
        out: &mut Vec<Flat>,
    ) {
        if node.node_ref.is_some() {
            let mut bare = node.clone();
            bare.children = Vec::new();
            out.push(Flat {
                node: bare,
                around: around.iter().rev().cloned().collect(),
                heading: heading.clone(),
            });
        }
        if node.role == "heading" && !node.name.is_empty() {
            *heading = Some(node.name.clone());
        }
        let named = !node.name.is_empty() && !node.children.is_empty();
        if named {
            around.push((node.role.clone(), node.name.clone()));
        }
        for child in &node.children {
            walk(child, around, heading, out);
        }
        if named {
            around.pop();
        }
    }
    let mut out = Vec::new();
    let mut heading = None;
    for node in nodes {
        walk(node, &mut Vec::new(), &mut heading, &mut out);
    }
    out
}

/// Finds the one node `locator` names in a snapshot's nodes.
///
/// # Errors
/// A [`Miss`] when no node, or more than one, matches.
pub fn locate(nodes: &[SnapshotNode], locator: &Locator) -> Result<Found, Miss> {
    let all = flatten(nodes);
    let role = locator
        .role
        .as_deref()
        .map(str::trim)
        .map(str::to_lowercase);
    let of_role: Vec<&Flat> = all
        .iter()
        .filter(|f| {
            role.as_deref()
                .is_none_or(|r| f.node.role.to_lowercase() == r)
        })
        .collect();

    let mut pool = of_role.clone();
    if let Some(name) = locator.name.as_deref().map(norm).filter(|n| !n.is_empty()) {
        let exact: Vec<&Flat> = pool
            .iter()
            .copied()
            .filter(|f| norm(&f.node.name) == name)
            .collect();
        pool = if exact.is_empty() {
            pool.into_iter()
                .filter(|f| norm(&f.node.name).contains(&name))
                .collect()
        } else {
            exact
        };
    }
    if let Some(near) = locator.near.as_deref().filter(|n| !n.trim().is_empty()) {
        let scored: Vec<(usize, &Flat)> = pool
            .iter()
            .filter_map(|f| f.distance(near).map(|d| (d, *f)))
            .collect();
        let best = scored.iter().map(|(d, _)| *d).min();
        pool = scored
            .into_iter()
            .filter(|(d, _)| Some(*d) == best)
            .map(|(_, f)| f)
            .collect();
    }

    match pool.as_slice() {
        [one] => Ok(Found {
            node: one.node.clone(),
            line: one.line(),
        }),
        [] => Err(Miss::Gone {
            candidates: closest(&of_role, locator),
        }),
        many => Err(Miss::Ambiguous {
            count: many.len(),
            candidates: many.iter().take(CANDIDATES).map(|f| f.line()).collect(),
        }),
    }
}

/// The nodes most like what `locator` asked for, by words shared with its name and near.
fn closest(pool: &[&Flat], locator: &Locator) -> Vec<String> {
    let wanted: Vec<String> = [&locator.name, &locator.near]
        .into_iter()
        .flatten()
        .flat_map(|s| norm(s).split(' ').map(str::to_owned).collect::<Vec<_>>())
        .filter(|w| !w.is_empty())
        .collect();
    let score = |f: &Flat| {
        let hay = norm(&format!(
            "{} {}",
            f.node.name,
            f.around.first().map_or("", |(_, n)| n.as_str())
        ));
        wanted.iter().filter(|w| hay.contains(w.as_str())).count()
    };
    let mut ranked: Vec<(usize, usize, &Flat)> = pool
        .iter()
        .enumerate()
        .map(|(i, f)| (score(f), i, *f))
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    ranked
        .into_iter()
        .take(CANDIDATES)
        .map(|(_, _, f)| f.line())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tandem_core::NodeRef;

    fn n(role: &str, name: &str, r: &str, children: Vec<SnapshotNode>) -> SnapshotNode {
        SnapshotNode {
            node_ref: (!r.is_empty()).then(|| NodeRef::from(r)),
            role: role.to_owned(),
            name: name.to_owned(),
            children,
            ..SnapshotNode::default()
        }
    }

    fn orders() -> Vec<SnapshotNode> {
        let row = |id: &str, who: &str, r: u32| {
            n(
                "row",
                &format!("#{id} | {who} | Pending"),
                &format!("e{r}"),
                vec![
                    n(
                        "combobox",
                        &format!("Status for order {id}"),
                        &format!("e{}", r + 1),
                        vec![],
                    ),
                    n("button", "Save", &format!("e{}", r + 2), vec![]),
                ],
            )
        };
        vec![
            n("heading", "Orders", "e1", vec![]),
            n(
                "table",
                "",
                "e2",
                vec![
                    row("4013", "Kwame Asante", 10),
                    row("4014", "Kofi Mensah", 20),
                    row("4078", "Kofi Mensa", 30),
                ],
            ),
            n("link", "Next", "e40", vec![]),
        ]
    }

    fn loc(role: &str, name: &str, near: Option<&str>) -> Locator {
        Locator {
            role: Some(role.to_owned()),
            name: Some(name.to_owned()),
            near: near.map(str::to_owned),
        }
    }

    #[test]
    fn near_picks_the_button_in_the_right_row() {
        let found = locate(&orders(), &loc("button", "Save", Some("4014"))).unwrap();
        assert_eq!(found.node.node_ref, Some(NodeRef::from("e22")));
        assert_eq!(
            found.line,
            "button \"Save\" [e22] in row \"#4014 | Kofi Mensah | Pending\""
        );
        let err = locate(&orders(), &loc("button", "Save", None)).unwrap_err();
        assert!(matches!(err, Miss::Ambiguous { count: 3, .. }), "{err:?}");
    }

    #[test]
    fn names_match_exactly_before_they_match_a_part() {
        let found = locate(&orders(), &loc("combobox", "status for  ORDER 4078", None)).unwrap();
        assert_eq!(found.node.node_ref, Some(NodeRef::from("e31")));
        // A part matches when only one node holds it.
        let found = locate(&orders(), &loc("link", "nex", None)).unwrap();
        assert_eq!(found.node.name, "Next");
        // A part that is also a part of a lookalike is refused, never guessed.
        let mensah = locate(&orders(), &loc("row", "Kofi Mensah", None)).unwrap();
        assert_eq!(mensah.node.node_ref, Some(NodeRef::from("e20")));
        let both = locate(&orders(), &loc("row", "Kofi Mensa", None)).unwrap_err();
        assert!(matches!(both, Miss::Ambiguous { count: 2, .. }), "{both:?}");
    }

    #[test]
    fn a_gone_target_lists_what_is_there_now() {
        let err = locate(&orders(), &loc("button", "Save", Some("4999"))).unwrap_err();
        let Miss::Gone { candidates } = &err else {
            panic!("{err:?}")
        };
        assert_eq!(candidates.len(), 3);
        let message = err.message(
            &loc("button", "Save", Some("4999")),
            Some("button \"Save\" [e9] in row \"#4999\""),
        );
        assert!(
            message.starts_with("target gone: no button \"Save\" near \"4999\". When saved it was: button \"Save\" [e9]"),
            "{message}"
        );
        assert!(
            message.contains("Now on the page: button \"Save\" [e12]"),
            "{message}"
        );
        let none = locate(&orders(), &loc("slider", "Volume", None)).unwrap_err();
        assert!(
            none.message(&loc("slider", "Volume", None), None)
                .ends_with("Nothing like it is on the page now")
        );
    }

    #[test]
    fn the_heading_before_counts_as_near() {
        let page = vec![
            n("heading", "Billing", "e1", vec![]),
            n("textbox", "Email", "e2", vec![]),
            n("heading", "Shipping", "e3", vec![]),
            n("textbox", "Email", "e4", vec![]),
        ];
        let found = locate(&page, &loc("textbox", "Email", Some("shipping"))).unwrap();
        assert_eq!(found.node.node_ref, Some(NodeRef::from("e4")));
    }

    #[test]
    fn a_locator_needs_a_role_or_a_name() {
        assert!(Locator::default().check().is_err());
        assert!(loc("button", "", None).check().is_ok());
        let parsed: Locator = serde_json::from_str(r#"{"name":"Save"}"#).unwrap();
        assert_eq!(parsed.describe(), "node \"Save\"");
    }
}
