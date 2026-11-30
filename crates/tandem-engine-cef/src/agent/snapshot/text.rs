//! Snapshot text: one line per node, indented by depth, like Playwright's YAML.
//!
//! ```text
//! - heading "Orders" [level=1] [ref=e4]
//! - textbox "Email" [required] [ref=e9] value="a@b.c"
//! - link "Docs" [ref=e12] url=./docs/
//! - combobox "Status" [ref=e14] value="Pending" options="Pending | Shipped"
//! - text: Shipping is free over $50.
//! - list "Results" [ref=e20]:
//!   - … 4,980 more items
//! ```

use url::Url;

use super::Item;

/// Longest name shown for a node that is not text.
const NAME_MAX: usize = 160;

/// Most options a dropdown's line shows. `selectOption` takes any of them by label,
/// and says what there is when it misses.
const OPTIONS_MAX: usize = 25;

/// Every line of `items`, uncapped.
pub(crate) fn lines(items: &[Item], page: Option<&Url>) -> Vec<String> {
    let mut out = Vec::new();
    let mut last = &[][..];
    for item in items {
        push(&mut out, item, 0, page, &mut last);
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

/// `last` is the options of the dropdown before, so a table with one in each row
/// lists them once.
fn push<'a>(
    out: &mut Vec<String>,
    item: &'a Item,
    depth: usize,
    page: Option<&Url>,
    last: &mut &'a [String],
) {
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
            line.push_str(&format!(" url={}", relative(url, page)));
        }
        if !item.options.is_empty() && item.options == *last {
            line.push_str(" options=as above");
        } else if !item.options.is_empty() {
            line.push_str(&format!(" options=\"{}\"", quoted(&options(&item.options))));
            *last = &item.options;
        }
        if !shown(item).is_empty() {
            line.push(':');
        }
        line
    };
    out.push(line);
    for child in shown(item) {
        push(out, child, depth + 1, page, last);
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

/// A dropdown's options joined by ` | `, as a row's cells are, the first
/// [`OPTIONS_MAX`] of a long list.
fn options(all: &[String]) -> String {
    let shown: Vec<String> = all.iter().take(OPTIONS_MAX).map(|o| short(o)).collect();
    let mut joined = shown.join(" | ");
    if all.len() > OPTIONS_MAX {
        let more = super::view::thousands(all.len() - OPTIONS_MAX);
        joined.push_str(&format!(" | … {more} more"));
    }
    joined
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

/// A same-origin URL in its shortest form that `navigate` resolves against the page:
/// `#part` on the same page, `?q` for another query, `./rest` below the page's folder,
/// or else its path. Other origins stay whole.
fn relative(url: &str, page: Option<&Url>) -> String {
    let Some(page) = page else {
        return url.to_owned();
    };
    let origin = page.origin().ascii_serialization();
    let Some(path) = url.strip_prefix(&origin).filter(|p| p.starts_with('/')) else {
        return url.to_owned();
    };
    let (here, query) = (page.path(), page.query());
    let mut best = path.to_owned();
    let mut offer = |form: String| {
        if form.len() < best.len() {
            best = form;
        }
    };
    let (before_hash, hash) = path
        .split_once('#')
        .map_or((path, None), |(b, h)| (b, Some(h)));
    let (link_path, link_query) = before_hash
        .split_once('?')
        .map_or((before_hash, None), |(p, q)| (p, Some(q)));
    if link_path == here {
        if link_query == query {
            if let Some(h) = hash {
                offer(format!("#{h}"));
            }
        } else if link_query.is_some() {
            offer(path[link_path.len()..].to_owned());
        }
    }
    let folder = &here[..here.rfind('/').map_or(0, |i| i + 1)];
    if folder.len() > 1
        && let Some(rest) = path.strip_prefix(folder)
    {
        offer(format!("./{rest}"));
    }
    best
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
        let page = Url::parse("http://127.0.0.1:8740/").ok();
        let lines = lines(&items, page.as_ref());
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

    #[test]
    fn links_take_the_shortest_form_that_resolves() {
        let page = Url::parse("http://a.test/r/x/shop/?page=2#/list").ok();
        let short = |url: &str| relative(url, page.as_ref());
        assert_eq!(short("http://a.test/r/x/shop/?page=2#/p/7"), "#/p/7");
        assert_eq!(short("http://a.test/r/x/shop/?page=3"), "?page=3");
        assert_eq!(short("http://a.test/r/x/shop/item.html"), "./item.html");
        assert_eq!(short("http://a.test/r/x/shop/"), "./");
        assert_eq!(short("http://a.test/r/y/"), "/r/y/");
        assert_eq!(short("http://b.test/r/x/shop/"), "http://b.test/r/x/shop/");
        // At the root, a path is already as short as it gets.
        let root = Url::parse("http://a.test/search?q=1").ok();
        assert_eq!(relative("http://a.test/dp/42", root.as_ref()), "/dp/42");
        for form in ["#/p/7", "?page=3", "./item.html", "./"] {
            let resolved = page.as_ref().and_then(|p| p.join(form).ok());
            assert!(resolved.is_some_and(|u| u.as_str().starts_with("http://a.test/r/x/shop/")));
        }
    }

    #[test]
    fn a_dropdown_lists_its_options_on_its_own_line() {
        let item = |n: usize| Item {
            role: "combobox".into(),
            name: "Country".into(),
            node_ref: Some("e4".into()),
            value: Some("Chad".into()),
            options: (1..=n).map(|i| format!("C{i}")).collect(),
            ..Item::default()
        };
        assert_eq!(
            lines(&[item(3), item(3), item(2), item(3)], None),
            [
                "- combobox \"Country\" [ref=e4] value=\"Chad\" options=\"C1 | C2 | C3\"",
                "- combobox \"Country\" [ref=e4] value=\"Chad\" options=as above",
                "- combobox \"Country\" [ref=e4] value=\"Chad\" options=\"C1 | C2\"",
                "- combobox \"Country\" [ref=e4] value=\"Chad\" options=\"C1 | C2 | C3\"",
            ]
        );
        let long = &lines(&[item(OPTIONS_MAX + 230)], None)[0];
        assert!(long.ends_with("| C25 | … 230 more\""), "{long}");
    }
}
