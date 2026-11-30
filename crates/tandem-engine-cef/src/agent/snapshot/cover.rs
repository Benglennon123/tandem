//! What covers a click's target, said with the controls inside it, so an agent can
//! close a cookie banner or a popup without a snapshot first.

use tandem_core::SnapshotMode;

use super::{Item, Read, text, view};

/// Most controls named, so a big overlay still fits on one line.
const MAX_CONTROLS: usize = 6;

impl Read {
    /// The ref of the node that covers a target, found by its role and the start of
    /// its name, then the controls inside it: `[ref=e30], with link "No thanks"
    /// [ref=e35] and button "Claim" [ref=e34]`. Empty when it is not found.
    pub(crate) fn covering(&self, role: &str, name: &str) -> String {
        let Some(cover) = find(&self.items, role, name) else {
            return String::new();
        };
        let mut out = cover
            .node_ref
            .as_ref()
            .map(|r| format!(" [ref={r}]"))
            .unwrap_or_default();
        let mut controls = Vec::new();
        actionable(
            &view::mode(cover.children.clone(), SnapshotMode::Interactive),
            &mut controls,
        );
        let left = controls.len().saturating_sub(MAX_CONTROLS);
        let said: Vec<String> = controls
            .into_iter()
            .take(MAX_CONTROLS)
            .map(|c| one_line(c, self.origin.as_deref()))
            .collect();
        if let Some((last, rest)) = said.split_last() {
            out.push_str(", with ");
            if !rest.is_empty() {
                out.push_str(&rest.join(", "));
                out.push_str(if left > 0 { ", " } else { " and " });
            }
            out.push_str(last);
            if left > 0 {
                out.push_str(&format!(" and {left} more"));
            }
        }
        out
    }
}

fn find<'a>(items: &'a [Item], role: &str, name: &str) -> Option<&'a Item> {
    items.iter().find_map(|item| {
        let hit = item.role == role && !name.is_empty() && item.name.starts_with(name);
        if hit {
            Some(item)
        } else {
            find(&item.children, role, name)
        }
    })
}

fn actionable(items: &[Item], out: &mut Vec<Item>) {
    for item in items {
        if item.actionable {
            out.push(Item {
                children: Vec::new(),
                ..item.clone()
            });
        } else {
            actionable(&item.children, out);
        }
    }
}

fn one_line(item: Item, origin: Option<&str>) -> String {
    let lines = text::lines(&[item], origin);
    let line = lines.first().map(String::as_str).unwrap_or_default();
    line.trim_start_matches("- ")
        .trim_end_matches(':')
        .to_owned()
}
