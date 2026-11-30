//! Names for records that hold controls. Interactive mode leaves text out, so an
//! inbox row showed only its "Open" button, never its sender, date or attachment.
//! An unnamed list item, row or article with a control in it is named by its other
//! text, short, so rows stay apart and a named record frames its controls for
//! `near`.

use super::Item;

/// Roles that are one record each.
const RECORDS: &[&str] = &["listitem", "row", "article"];

/// Longest name a record gets from its text. A longer one is cut with `…`.
const NAME_MAX: usize = 80;

/// Between the parts of a record's text.
const JOIN: &str = " · ";

/// Names every unnamed record that holds a control, from the text outside its
/// controls.
pub(crate) fn name(items: &mut [Item]) {
    for item in items {
        name(&mut item.children);
        if RECORDS.contains(&item.role.as_str())
            && item.name.is_empty()
            && !item.cells
            && holds_control(&item.children)
        {
            let mut parts = Vec::new();
            loose_text(&item.children, &mut parts);
            item.name = short(&parts.join(JOIN));
        }
    }
}

fn holds_control(items: &[Item]) -> bool {
    items
        .iter()
        .any(|i| i.actionable || holds_control(&i.children))
}

/// Text that is not inside a control, whose name says it already.
fn loose_text<'a>(items: &'a [Item], out: &mut Vec<&'a str>) {
    for item in items {
        if item.is_text() {
            let text = item.name.trim();
            if !text.is_empty() {
                out.push(text);
            }
        } else if !item.actionable {
            loose_text(&item.children, out);
        }
    }
}

fn short(s: &str) -> String {
    if s.chars().count() <= NAME_MAX {
        return s.to_owned();
    }
    let cut: String = s.chars().take(NAME_MAX).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(role: &str, name: &str, children: Vec<Item>) -> Item {
        Item {
            role: role.into(),
            name: name.into(),
            actionable: matches!(role, "button" | "checkbox"),
            children,
            ..Item::default()
        }
    }

    fn row(from: &str, subject: &str, date: &str) -> Item {
        node(
            "listitem",
            "",
            vec![
                node("checkbox", &format!("Select {subject}"), vec![]),
                Item::text(from.into()),
                node("button", subject, vec![Item::text(subject.into())]),
                node("generic", "", vec![Item::text(date.into())]),
            ],
        )
    }

    #[test]
    fn a_row_with_controls_is_named_by_its_other_text() {
        let mut page = vec![node(
            "list",
            "",
            vec![
                row("Leo Brandt", "Notes", "19:59"),
                row("Aisha Bello", "Notes", "18:12 invoice-4.pdf"),
            ],
        )];
        name(&mut page);
        let names: Vec<_> = page[0].children.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            ["Leo Brandt · 19:59", "Aisha Bello · 18:12 invoice-4.pdf"]
        );
    }

    #[test]
    fn a_named_record_or_one_with_no_control_keeps_its_name() {
        let mut page = vec![
            node("row", "A-1 | Pending", vec![node("button", "Edit", vec![])]),
            node("listitem", "", vec![Item::text("Plain".into())]),
        ];
        name(&mut page);
        assert_eq!(page[0].name, "A-1 | Pending");
        assert_eq!(page[1].name, "");
    }

    #[test]
    fn a_long_name_is_cut() {
        let long = "word ".repeat(40);
        let mut page = vec![row(&long, "Notes", "19:59")];
        name(&mut page);
        assert!(page[0].name.ends_with('…'), "{}", page[0].name);
        assert!(page[0].name.chars().count() <= NAME_MAX + 1);
    }
}
