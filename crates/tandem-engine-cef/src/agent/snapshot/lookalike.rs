//! Telling lookalike controls apart in interactive mode.
//!
//! A list of requests, products or orders often gives every row the same buttons:
//! six `button "Approve"`, each with its own ref but nothing to say whose it is.
//! Interactive mode drops text, so for those it keeps the line of text just before
//! the control in the same container, which is usually the row's own label. Controls
//! with a role and name of their own keep the snapshot as short as before.

use std::collections::HashMap;

use super::Item;

/// The most characters of context text kept for a lookalike control.
pub(crate) const MAX_CONTEXT: usize = 120;

/// The role and name of every control that shows more than once in `items`.
#[derive(Debug, Default)]
pub(crate) struct Lookalikes(HashMap<(String, String), usize>);

impl Lookalikes {
    /// Counts the controls in `items` and their subtrees.
    pub(crate) fn find(items: &[Item]) -> Self {
        let mut counts = Lookalikes::default();
        counts.add(items);
        counts.0.retain(|_, n| *n > 1);
        counts
    }

    fn add(&mut self, items: &[Item]) {
        for item in items {
            if item.actionable {
                let key = (item.role.clone(), item.name.clone());
                *self.0.entry(key).or_default() += 1;
            }
            self.add(&item.children);
        }
    }

    /// Whether `item` is a control that another one on the page looks just like.
    pub(crate) fn has(&self, item: &Item) -> bool {
        item.actionable && self.0.contains_key(&(item.role.clone(), item.name.clone()))
    }
}

/// The text kept in front of a lookalike, cut to its last [`MAX_CONTEXT`]
/// characters. Text runs merge, so the end is the part nearest the control.
pub(crate) fn context(mut text: Item) -> Item {
    let count = text.name.chars().count();
    if count > MAX_CONTEXT {
        let tail: String = text.name.chars().skip(count + 1 - MAX_CONTEXT).collect();
        text.name = format!("…{}", tail.trim_start());
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(role: &str, name: &str) -> Item {
        Item {
            role: role.to_owned(),
            name: name.to_owned(),
            actionable: true,
            ..Item::default()
        }
    }

    #[test]
    fn controls_that_repeat_are_lookalikes() {
        let row = Item {
            role: "listitem".to_owned(),
            children: vec![control("button", "Approve")],
            ..Item::default()
        };
        let items = [
            control("button", "Approve"),
            row,
            control("button", "Save"),
            control("link", "Approve"),
        ];
        let found = Lookalikes::find(&items);
        assert!(found.has(&control("button", "Approve")));
        assert!(!found.has(&control("button", "Save")));
        assert!(!found.has(&control("link", "Approve")));
        let mut heading = control("button", "Approve");
        heading.actionable = false;
        assert!(!found.has(&heading));
    }

    #[test]
    fn long_context_is_cut() {
        let long = format!("{} Grace Hopper wants access.", "Intro. ".repeat(40));
        let kept = context(Item::text(long));
        assert!(kept.name.chars().count() <= MAX_CONTEXT);
        assert!(kept.name.starts_with('…'));
        assert!(kept.name.ends_with("Grace Hopper wants access."));
        assert_eq!(context(Item::text("Ada".into())).name, "Ada");
    }
}
