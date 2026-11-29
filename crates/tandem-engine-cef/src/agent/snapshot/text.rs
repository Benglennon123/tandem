//! Snapshot text: one line per node, indented by depth, like Playwright's YAML.
//!
//! ```text
//! - heading "Orders" [level=1] [ref=e4]
//! - textbox "Email" [required] [ref=e9] value="a@b.c"
//! - link "Docs" [ref=e12] url=/docs/
//! - text: Shipping is free over $50.
//! - list "Results" [ref=e20]:
//!   - … 4,980 more items
//! ```

use super::Item;

/// Longest name shown for a node that is not text.
const NAME_MAX: usize = 160;

/// Every line of `items`, uncapped.
pub(crate) fn lines(items: &[Item], origin: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    for item in items {
        push(&mut out, item, 0, origin);
    }
    out
}

/// The bytes `lines` take once joined.
pub(crate) fn bytes(lines: &[String]) -> usize {
    lines.iter().map(|l| l.len() + 1).sum()
}

/// Joins lines, stopping before `max_bytes`. True when it had to stop.
pub(crate) fn capped(lines: &[String], max_bytes: usize) -> (String, bool) {
    let mut text = String::new();
    for line in lines {
        if text.len() + line.len() + 1 > max_bytes {
            let size = if max_bytes >= 1024 {
                format!("{} KB", max_bytes / 1024)
            } else {
                format!("{max_bytes} bytes")
            };
            text.push_str(&format!(
                "… cut at {size}. Pass query or ref to read less, or a larger max_bytes.\n"
            ));
            return (text, true);
        }
        text.push_str(line);
        text.push('\n');
    }
    (text, false)
}

fn push(out: &mut Vec<String>, item: &Item, depth: usize, origin: Option<&str>) {
    let indent = "  ".repeat(depth);
    let line = if item.is_text() {
        format!("{indent}- text: {}", item.name)
    } else if item.role == "more" {
        format!("{indent}- {}", item.name)
    } else {
        let mut line = format!("{indent}- {}", item.role);
        if !item.name.is_empty() {
            line.push_str(&format!(" \"{}\"", quoted(&short(&item.name))));
        }
        for state in &item.states {
            line.push_str(&format!(" [{state}]"));
        }
        if let Some(r) = &item.node_ref {
            line.push_str(&format!(" [ref={r}]"));
        }
        if let Some(value) = &item.value {
            line.push_str(&format!(" value=\"{}\"", quoted(&short(value))));
        }
        if let Some(near) = &item.near {
            line.push_str(&format!(" near=\"{}\"", quoted(near)));
        }
        if let Some(url) = &item.url {
            line.push_str(&format!(" url={}", relative(url, origin)));
        }
        if !shown(item).is_empty() {
            line.push(':');
        }
        line
    };
    out.push(line);
    for child in shown(item) {
        push(out, child, depth + 1, origin);
    }
}

/// The children that get lines. A row's cells are in its name already, so it shows
/// only what is inside them.
fn shown(item: &Item) -> Vec<&Item> {
    if item.cells {
        item.children.iter().flat_map(|c| &c.children).collect()
    } else {
        item.children.iter().collect()
    }
}

fn quoted(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn short(s: &str) -> String {
    if s.chars().count() <= NAME_MAX {
        return s.to_owned();
    }
    let cut: String = s.chars().take(NAME_MAX).collect();
    format!("{cut}…")
}

/// A same-origin URL as its path, which is all an agent needs to tell links apart.
fn relative<'a>(url: &'a str, origin: Option<&str>) -> &'a str {
    match origin.and_then(|o| url.strip_prefix(o)) {
        Some(path) if path.starts_with('/') => path,
        _ => url,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_read_like_playwright() {
        let items = vec![Item {
            role: "list".into(),
            name: "Results".into(),
            node_ref: Some("e20".into()),
            children: vec![
                Item {
                    role: "link".into(),
                    name: "Say \"hi\"".into(),
                    node_ref: Some("e21".into()),
                    url: Some("http://127.0.0.1:8740/docs/".into()),
                    ..Item::default()
                },
                Item {
                    role: "checkbox".into(),
                    name: "Gift".into(),
                    states: vec!["checked".into()],
                    node_ref: Some("f1e3".into()),
                    ..Item::default()
                },
                Item::text("Free over $50.".into()),
            ],
            ..Item::default()
        }];
        let lines = lines(&items, Some("http://127.0.0.1:8740"));
        assert_eq!(
            lines,
            [
                "- list \"Results\" [ref=e20]:",
                "  - link \"Say \\\"hi\\\"\" [ref=e21] url=/docs/",
                "  - checkbox \"Gift\" [checked] [ref=f1e3]",
                "  - text: Free over $50.",
            ]
        );
        let (text, cut) = capped(&lines, 60);
        assert!(cut);
        assert!(text.starts_with("- list"));
        assert!(text.ends_with("or a larger max_bytes.\n"), "{text}");
        assert!(!capped(&lines, 10_000).1);
    }
}
