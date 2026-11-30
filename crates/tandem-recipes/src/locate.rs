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
//!    or other named node around them that contains it, else the line of text just before
//!    them, else the heading before them. The outline joins the text between two
//!    controls into one line, so on a list of plain cards that line is the card's.
//!    Controls in a row share it, back to the last node like them, with the same role
//!    and name, so each Deny on the list has its own card's line.
//! 4. Exactly one left is found. None or several is a [`Miss`], with what is there now.

use serde::{Deserialize, Serialize};
use tandem_core::SnapshotNode;

/// How many candidates a miss lists.
const CANDIDATES: usize = 5;
/// Longest context shown in a line.
const CONTEXT_CHARS: usize = 72;
/// The distance the text just before a node counts as, behind any node around it.
const TEXT_DISTANCE: usize = 500;
/// The distance a heading before the node counts as, behind any text before it.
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
    /// The node, without its children, except that a row keeps its cells. Its ref is
    /// good on today's page.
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
    /// The line of text just before it, unless the last node like it came after it.
    before: Option<String>,
    /// The last heading before it in document order.
    heading: Option<String>,
}

impl Flat {
    fn line(&self) -> String {
        line(&self.node, self.around.first())
    }

    /// How close `near` is: 1 for the node right around it, more further out, then
    /// the text before it, then the heading before it.
    fn distance(&self, near: &str) -> Option<usize> {
        let near = norm(near);
        if let Some(at) = self
            .around
            .iter()
            .position(|(_, name)| norm(name).contains(&near))
        {
            return Some(at + 1);
        }
        if self
            .before
            .as_deref()
            .is_some_and(|t| norm(t).contains(&near))
        {
            return Some(TEXT_DISTANCE);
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

/// What a walk has passed so far, in document order.
#[derive(Default)]
struct Passed {
    /// Named nodes around the current one, outermost first, as role and name.
    around: Vec<(String, String)>,
    /// The last heading.
    heading: Option<String>,
    /// Every line of text.
    texts: Vec<String>,
    /// For each role and name, how many lines of text there were at its last node.
    last: std::collections::HashMap<(String, String), usize>,
}

fn flatten(nodes: &[SnapshotNode]) -> Vec<Flat> {
    fn walk(node: &SnapshotNode, at: &mut Passed, out: &mut Vec<Flat>) {
        if node.node_ref.is_some() {
            let mut bare = node.clone();
            // A row keeps its cells, so a script can reach one by its column.
            if node.role == "row" {
                for cell in &mut bare.children {
                    cell.children = Vec::new();
                }
            } else {
                bare.children = Vec::new();
            }
            let kind = (node.role.clone(), node.name.clone());
            let from = at.last.insert(kind, at.texts.len()).unwrap_or(0);
            out.push(Flat {
                node: bare,
                around: at.around.iter().rev().cloned().collect(),
                before: at.texts[from..].last().cloned(),
                heading: at.heading.clone(),
            });
        }
        if node.role == "heading" && !node.name.is_empty() {
            at.heading = Some(node.name.clone());
        }
        if node.role == "text" && !node.name.trim().is_empty() {
            at.texts.push(node.name.clone());
        }
        let named = !node.name.is_empty() && !node.children.is_empty();
        if named {
            at.around.push((node.role.clone(), node.name.clone()));
        }
        for child in &node.children {
            walk(child, at, out);
        }
        if named {
            at.around.pop();
        }
    }
    let mut out = Vec::new();
    let mut at = Passed::default();
    for node in nodes {
        at.around.clear();
        walk(node, &mut at, &mut out);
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
    fn a_row_keeps_its_cells_and_nothing_else_does() {
        let row = locate(&orders(), &loc("row", "Kofi Mensah", None)).unwrap();
        let cells: Vec<&str> = row.node.children.iter().map(|c| c.role.as_str()).collect();
        assert_eq!(cells, ["combobox", "button"]);
        let table = locate(&orders(), &loc("link", "Next", None)).unwrap();
        assert!(table.node.children.is_empty());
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
    fn the_text_before_ties_a_button_to_its_card() {
        let text = |t: &str| n("text", t, "", vec![]);
        let card = |who: &str, a: &str, d: &str| {
            vec![
                text(&format!("{who} wants access to Billing.")),
                n("button", "Approve", a, vec![]),
                n("button", "Deny", d, vec![]),
            ]
        };
        let mut page = vec![n("heading", "Access requests", "e1", vec![])];
        page.extend(card("Alan Tuning (Research)", "e2", "e3"));
        page.extend(card("Alan Turing (Research)", "e4", "e5"));
        page.extend(card("Grace Hopper (Finance)", "e6", "e7"));
        let deny = locate(&page, &loc("button", "Deny", Some("alan turing"))).unwrap();
        assert_eq!(deny.node.node_ref, Some(NodeRef::from("e5")));
        let approve = locate(&page, &loc("button", "Approve", Some("Grace Hopper"))).unwrap();
        assert_eq!(approve.node.node_ref, Some(NodeRef::from("e6")));
        // A lookalike never passes for the name.
        let none = locate(&page, &loc("button", "Deny", Some("Ada Lovelace"))).unwrap_err();
        assert!(matches!(none, Miss::Gone { .. }), "{none:?}");
    }

    #[test]
    fn only_the_line_just_before_counts() {
        let text = |t: &str| n("text", t, "", vec![]);
        // Alan Turing's card lost its buttons. Grace Hopper's Deny must not answer for it.
        let page = vec![
            text("Alan Turing. Denied."),
            n("link", "Details", "e1", vec![]),
            text("Grace Hopper"),
            n("button", "Deny", "e2", vec![]),
            n("button", "Deny", "e3", vec![]),
        ];
        let gone = locate(&page, &loc("button", "Deny", Some("Alan Turing"))).unwrap_err();
        assert!(matches!(gone, Miss::Gone { .. }), "{gone:?}");
        // A second Deny in a row has no line of its own, so it never takes the first's.
        let one = locate(&page, &loc("button", "Deny", Some("Grace"))).unwrap();
        assert_eq!(one.node.node_ref, Some(NodeRef::from("e2")));
    }

    #[test]
    fn a_node_around_beats_the_text_before() {
        let text = |t: &str| n("text", t, "", vec![]);
        let page = vec![
            text("Kofi Mensah"),
            n("button", "Save", "e2", vec![]),
            n(
                "row",
                "Kofi Mensah",
                "e3",
                vec![n("button", "Save", "e4", vec![])],
            ),
        ];
        let found = locate(&page, &loc("button", "Save", Some("Kofi"))).unwrap();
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
