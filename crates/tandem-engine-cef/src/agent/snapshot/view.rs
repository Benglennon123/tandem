//! Choosing what a snapshot shows: one subtree, interactive or full, a query, and
//! long lists cut short.

use tandem_core::{NodeRef, SnapshotMode};

use super::Item;

/// A node with more children than this shows only the first [`COLLAPSE_KEEP`].
const COLLAPSE_AT: usize = 60;
/// How many children a collapsed node still shows.
const COLLAPSE_KEEP: usize = 40;

/// Roles that stay in interactive mode when they hold something to act on, so the
/// agent sees where a control sits.
const CONTEXT: &[&str] = &[
    "dialog",
    "alertdialog",
    "form",
    "navigation",
    "table",
    "grid",
    "row",
    "list",
    "listitem",
    "menu",
    "menubar",
    "tablist",
    "tabpanel",
    "radiogroup",
    "group",
    "region",
    "toolbar",
    "tree",
    "search",
    "iframe",
    "article",
];

/// Live regions, where a page says what an action did. Interactive mode keeps them
/// whole, text included, so a status line such as "Saved" shows in action diffs.
const LIVE: &[&str] = &["status", "alert"];

/// Roles that hold a part of a page rather than name one control. Focusable or not,
/// their text is prose.
const SECTIONS: &[&str] = &[
    "region",
    "group",
    "tabpanel",
    "article",
    "document",
    "main",
    "form",
    "navigation",
    "search",
    "complementary",
    "contentinfo",
    "banner",
    "toolbar",
];

/// The subtree whose root has this ref, if it is there.
pub(crate) fn subtree(items: &[Item], node_ref: &NodeRef) -> Option<Item> {
    for item in items {
        if item.node_ref.as_ref() == Some(node_ref) {
            return Some(item.clone());
        }
        if let Some(found) = subtree(&item.children, node_ref) {
            return Some(found);
        }
    }
    None
}

/// Keeps what `mode` asks for.
pub(crate) fn mode(items: Vec<Item>, mode: SnapshotMode) -> Vec<Item> {
    match mode {
        SnapshotMode::Full => items,
        SnapshotMode::Interactive => {
            let mut items = items;
            super::record::name(&mut items);
            super::near::annotate(&mut items);
            items.into_iter().flat_map(interactive).collect()
        }
    }
}

/// A control's own text stays when it says more than its name, such as a button
/// named "Flag order A-4721" that reads "Flagged". Text that repeats the name is gone
/// already.
fn interactive(mut item: Item) -> Vec<Item> {
    if item.is_text() {
        return Vec::new();
    }
    if LIVE.contains(&item.role.as_str()) {
        return if item.children.is_empty() {
            Vec::new()
        } else {
            vec![item]
        };
    }
    // A focusable section, such as a scrolling box of terms with `tabindex`, is
    // not a control, so its prose goes as any other prose does.
    let own_text = item.actionable && !SECTIONS.contains(&item.role.as_str());
    let children: Vec<Item> = std::mem::take(&mut item.children)
        .into_iter()
        .flat_map(|child| {
            if own_text && child.is_text() {
                vec![child]
            } else {
                interactive(child)
            }
        })
        .collect();
    let keep = item.actionable
        || item.role == "heading"
        || (!children.is_empty()
            && CONTEXT.contains(&item.role.as_str())
            && (!item.name.is_empty() || item.role == "iframe" || item.role == "dialog"));
    if keep {
        item.children = children;
        vec![item]
    } else {
        children
    }
}

/// Keeps nodes whose text matches `query`, with their subtrees and ancestors.
/// Matching ignores case.
pub(crate) fn query(items: Vec<Item>, query: &str) -> Vec<Item> {
    matching_children(items, &query.to_lowercase())
}

/// Roles that are one record, such as a comment. A match inside also keeps the
/// record's first part, which is most often who wrote it.
const RECORDS: &[&str] = &["article", "listitem", "row", "comment"];

fn matching(mut item: Item, query: &str) -> Option<Item> {
    if item.matches(query) {
        return Some(item);
    }
    if RECORDS.contains(&item.role.as_str()) {
        let mut children = std::mem::take(&mut item.children).into_iter();
        let first = children.next();
        let rest = matching_children(children.collect(), query);
        if rest.is_empty() && !first.as_ref().is_some_and(|f| has_match(f, query)) {
            return None;
        }
        item.children = first.into_iter().chain(rest).collect();
        return Some(item);
    }
    item.children = matching_children(std::mem::take(&mut item.children), query);
    (!item.children.is_empty()).then_some(item)
}

fn has_match(item: &Item, query: &str) -> bool {
    item.matches(query) || item.children.iter().any(|c| has_match(c, query))
}

/// The children that match, each after the nearest heading before it, so a match
/// says which section it is in.
fn matching_children(children: Vec<Item>, query: &str) -> Vec<Item> {
    let mut out = Vec::new();
    let mut heading: Option<Item> = None;
    for child in children {
        if child.role == "heading" && !child.matches(query) {
            heading = Some(child);
            continue;
        }
        if let Some(kept) = matching(child, query) {
            if kept.role != "heading" {
                out.extend(heading.take());
            } else {
                heading = None;
            }
            out.push(kept);
        }
    }
    out
}

/// Cuts long lists short, with a line that says how many were left out.
pub(crate) fn collapse(items: Vec<Item>) -> Vec<Item> {
    let mut items: Vec<Item> = items
        .into_iter()
        .map(|mut item| {
            item.children = collapse(std::mem::take(&mut item.children));
            item
        })
        .collect();
    if items.len() > COLLAPSE_AT {
        // What has focus stays, such as an editor a grid adds after its rows.
        let (focused, left): (Vec<Item>, Vec<Item>) = items
            .split_off(COLLAPSE_KEEP)
            .into_iter()
            .partition(Item::has_focus);
        items.push(Item::more(&left));
        items.extend(focused);
    }
    items
}

/// `items` cut `depth` levels down. A node whose children are cut away gets one line
/// that counts them, so the agent sees where to read on.
pub(crate) fn outline(items: &[Item], depth: usize) -> Vec<Item> {
    items
        .iter()
        .map(|item| {
            let mut kept = Item {
                children: Vec::new(),
                ..item.clone()
            };
            if depth > 0 {
                kept.children = outline(&item.children, depth - 1);
            } else if !item.children.is_empty() {
                let n: usize = item.children.iter().map(Item::count).sum();
                kept.children = vec![Item {
                    role: "more".to_owned(),
                    name: format!("… {} inside", thousands(n)),
                    ..Item::default()
                }];
            }
            kept
        })
        .collect()
}

/// How many levels `items` go down.
pub(crate) fn depth(items: &[Item]) -> usize {
    items
        .iter()
        .map(|i| 1 + depth(&i.children))
        .max()
        .unwrap_or(0)
}

impl Item {
    /// This node and every node below it.
    fn count(&self) -> usize {
        1 + self.children.iter().map(Item::count).sum::<usize>()
    }

    fn has_focus(&self) -> bool {
        self.states.iter().any(|s| s == "focused") || self.children.iter().any(Item::has_focus)
    }

    fn matches(&self, query: &str) -> bool {
        let has = |s: &str| s.to_lowercase().contains(query);
        has(&self.name)
            || self.value.as_deref().is_some_and(has)
            || self.url.as_deref().is_some_and(has)
            || self.options.iter().any(|o| has(o))
    }

    /// The line standing in for collapsed items, such as `… 4,980 more rows`.
    fn more(left: &[Item]) -> Self {
        let role = left.first().map(|i| i.role.as_str()).unwrap_or("item");
        let same = left.iter().all(|i| i.role == role);
        let noun = match (same, role) {
            (true, "text") => "lines".to_owned(),
            (true, "listitem") => "items".to_owned(),
            (true, "row") => "rows".to_owned(),
            (true, "option") => "options".to_owned(),
            (true, role) => format!("{role}s"),
            (false, _) => "items".to_owned(),
        };
        Self {
            role: "more".to_owned(),
            name: format!("… {} more {noun}", thousands(left.len())),
            ..Self::default()
        }
    }
}

/// `4980` as `4,980`.
pub(crate) fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(role: &str, name: &str, children: Vec<Item>) -> Item {
        Item {
            role: role.into(),
            name: name.into(),
            actionable: matches!(role, "button" | "link" | "textbox"),
            children,
            ..Item::default()
        }
    }

    #[test]
    fn interactive_keeps_controls_headings_and_named_context() {
        let page = vec![
            node("heading", "Orders", vec![]),
            Item::text("Some prose".into()),
            node(
                "row",
                "A-4721 Pending",
                vec![
                    node("cell", "A-4721", vec![]),
                    node("button", "Flag", vec![]),
                ],
            ),
            node("generic", "", vec![node("link", "Help", vec![])]),
            node("row", "No controls", vec![node("cell", "x", vec![])]),
        ];
        let kept = mode(page, SnapshotMode::Interactive);
        let roles: Vec<_> = kept.iter().map(|i| i.role.as_str()).collect();
        assert_eq!(roles, ["heading", "row", "link"]);
        assert_eq!(kept[1].children.len(), 1);
        assert_eq!(kept[1].children[0].name, "Flag");
    }

    #[test]
    fn a_match_in_a_record_keeps_who_wrote_it() {
        let comment = |who: &str, said: &str| {
            node(
                "article",
                "",
                vec![
                    Item::text(who.into()),
                    Item::text("Some numbers.".into()),
                    Item::text(said.into()),
                ],
            )
        };
        let page = vec![
            comment("tomas-v wrote", "Decision: LMDB."),
            comment("ana wrote", "+1"),
        ];
        let kept = query(page, "decision");
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].children.len(), 2);
        assert_eq!(kept[0].children[0].name, "tomas-v wrote");
        assert_eq!(kept[0].children[1].name, "Decision: LMDB.");
    }

    #[test]
    fn interactive_keeps_what_a_status_says() {
        let page = vec![
            node(
                "status",
                "",
                vec![node("generic", "", vec![Item::text("Saved.".into())])],
            ),
            node("alert", "", vec![]),
        ];
        let kept = mode(page, SnapshotMode::Interactive);
        assert_eq!(kept.len(), 1, "an empty alert says nothing");
        assert_eq!(kept[0].role, "status");
        assert_eq!(kept[0].children[0].children[0].name, "Saved.");
    }

    #[test]
    fn a_control_keeps_text_its_name_does_not_say() {
        let page = vec![node(
            "button",
            "Flag order A-4721",
            vec![Item::text("Flagged".into())],
        )];
        let kept = mode(page, SnapshotMode::Interactive);
        assert_eq!(kept[0].children.len(), 1);
        assert_eq!(kept[0].children[0].name, "Flagged");
    }

    #[test]
    fn a_query_keeps_matches_with_their_ancestors_and_subtrees() {
        let page = vec![node(
            "table",
            "Results",
            vec![
                node("row", "Nordics 9.1", vec![node("cell", "Nordics", vec![])]),
                node("row", "Iberia 4.2", vec![node("cell", "Iberia", vec![])]),
            ],
        )];
        let section = vec![
            node("heading", "4.3", vec![]),
            node("list", "", vec![node("listitem", "ttl now 600", vec![])]),
            node("heading", "4.2", vec![]),
            node("list", "", vec![node("listitem", "other", vec![])]),
        ];
        let kept = query(section, "ttl");
        let names: Vec<_> = kept.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["4.3", ""], "a match keeps its section's heading");

        let kept = query(page, "NORDICS");
        assert_eq!(kept[0].children.len(), 1);
        assert_eq!(kept[0].children[0].children[0].name, "Nordics");
        assert!(query(kept, "absent").is_empty());
    }

    #[test]
    fn an_outline_counts_what_it_leaves_out() {
        let page = vec![node(
            "region",
            "cache",
            vec![
                node("heading", "ttl", vec![]),
                node(
                    "list",
                    "x",
                    vec![node("link", "a", vec![]), node("link", "b", vec![])],
                ),
            ],
        )];
        assert_eq!(depth(&page), 3);
        let top = outline(&page, 0);
        assert_eq!(top[0].children.len(), 1);
        assert_eq!(top[0].children[0].name, "… 4 inside");
        let two = outline(&page, 1);
        assert_eq!(two[0].children[1].children[0].name, "… 2 inside");
        assert_eq!(outline(&page, 2), page);
    }

    #[test]
    fn long_lists_collapse_with_a_count() {
        let rows: Vec<Item> = (0..5020)
            .map(|i| node("row", &i.to_string(), vec![]))
            .collect();
        let kept = collapse(vec![node("table", "Big", rows)]);
        let table = &kept[0];
        assert_eq!(table.children.len(), COLLAPSE_KEEP + 1);
        assert_eq!(table.children[COLLAPSE_KEEP].name, "… 4,980 more rows");
        assert_eq!(thousands(999), "999");

        let mut rows: Vec<Item> = (0..100)
            .map(|i| node("row", &i.to_string(), vec![]))
            .collect();
        rows.push(Item {
            states: vec!["focused".into()],
            ..node("textbox", "Editor", vec![])
        });
        let kept = collapse(vec![node("grid", "Sheet", rows)]);
        let names: Vec<_> = kept[0].children[COLLAPSE_KEEP..]
            .iter()
            .map(|i| i.name.as_str())
            .collect();
        assert_eq!(
            names,
            ["… 60 more rows", "Editor"],
            "focus survives the cut"
        );
        assert_eq!(thousands(1_234_567), "1,234,567");
    }
}
