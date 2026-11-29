//! Context for controls that share a name. Interactive mode leaves text out, so
//! two "Approve" buttons for two requests look the same. Each such control gets
//! the text or heading just before it, as `near="…"`, unless a named row, list
//! item or article around it says which one it is already.

use std::collections::HashMap;

use super::Item;

/// Roles whose name tells their controls apart.
const FRAMES: &[&str] = &["row", "listitem", "article", "treeitem", "cell", "gridcell"];

/// Longest `near` shown. A longer text keeps its end.
const NEAR_MAX: usize = 60;

/// Sets `near` on every control whose role and name repeat, and whose frame, if
/// any, has no name.
pub(crate) fn annotate(items: &mut [Item]) {
    let mut counts = HashMap::new();
    count(items, &mut counts);
    let mut last = String::new();
    walk(items, &counts, &mut last, false);
}

fn count(items: &[Item], counts: &mut HashMap<(String, String), usize>) {
    for item in items {
        if item.actionable && !item.name.is_empty() {
            *counts
                .entry((item.role.clone(), item.name.clone()))
                .or_default() += 1;
        }
        count(&item.children, counts);
    }
}

fn walk(
    items: &mut [Item],
    counts: &HashMap<(String, String), usize>,
    last: &mut String,
    framed: bool,
) {
    for item in items {
        if item.is_text() || item.role == "heading" {
            if !item.name.trim().is_empty() {
                last.clone_from(&item.name);
            }
            if item.is_text() {
                continue;
            }
        }
        let key = (item.role.clone(), item.name.clone());
        let repeated = counts.get(&key).is_some_and(|n| *n > 1);
        if item.actionable && repeated && !framed && !last.is_empty() {
            item.near = Some(short(last));
        }
        let framed = framed || (FRAMES.contains(&item.role.as_str()) && !item.name.is_empty());
        walk(&mut item.children, counts, last, framed);
    }
}

fn short(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() <= NEAR_MAX {
        return s.to_owned();
    }
    // The end is what sits next to the control.
    let skip = s.chars().count() - NEAR_MAX;
    let cut: String = s.chars().skip(skip).collect();
    format!("…{}", cut.trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button(name: &str) -> Item {
        Item {
            role: "button".into(),
            name: name.into(),
            actionable: true,
            ..Item::default()
        }
    }

    #[test]
    fn repeated_controls_get_the_text_before_them() {
        let mut page = vec![
            Item::text("Grace Hopper (Finance) wants access to Billing exports.".into()),
            button("Approve"),
            button("Deny"),
            Item::text("Alan Turing (Research) wants access to Production.".into()),
            button("Approve"),
            button("Deny"),
            button("Help"),
        ];
        annotate(&mut page);
        let near: Vec<_> = page.iter().map(|i| i.near.as_deref()).collect();
        assert_eq!(
            near[1],
            Some("Grace Hopper (Finance) wants access to Billing exports.")
        );
        assert_eq!(
            near[5],
            Some("Alan Turing (Research) wants access to Production.")
        );
        assert_eq!(near[6], None);
    }

    #[test]
    fn a_named_row_says_it_already() {
        let row = |name: &str| Item {
            role: "row".into(),
            name: name.into(),
            children: vec![button("Edit")],
            ..Item::default()
        };
        let mut page = vec![Item::text("Orders".into()), row("A-1"), row("A-2")];
        annotate(&mut page);
        assert_eq!(page[1].children[0].near, None);
    }

    #[test]
    fn long_context_is_cut() {
        let text = format!(
            "{} Grace Hopper (Finance) wants access.",
            "Intro. ".repeat(10)
        );
        let near = short(&text);
        assert!(near.starts_with('…'), "{near}");
        assert!(
            near.ends_with("Grace Hopper (Finance) wants access."),
            "{near}"
        );
        assert!(near.chars().count() <= NEAR_MAX + 1);
    }
}
