//! `fillForm` keys: a ref, or a field's label found in the tab's outline.
//!
//! A label is matched exactly first, then as words in a name, ignoring case and the
//! `*` or `:` around it. A group of radios takes the option to pick as its value. A
//! label with no field on the page is skipped and named in `missing`, so one object can
//! fill each step of a wizard as it shows.

use serde_json::{Value, json};
use tandem_core::SnapshotNode;
use tandem_core::form::fillable;

/// The fields to fill, as `Action::Fill` takes them, and the labels not on the page.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Plan {
    /// `{ ref, value }` for each field found.
    pub fields: Vec<Value>,
    /// Labels with no field here.
    pub missing: Vec<String>,
}

/// Whether a key is a ref, such as `e12` or `f2e7`, rather than a label.
#[must_use]
pub(super) fn is_ref(key: &str) -> bool {
    let rest = match key.strip_prefix('f') {
        Some(frame) => match frame.split_once('e') {
            Some((n, rest)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => rest,
            _ => return false,
        },
        None => match key.strip_prefix('e') {
            Some(rest) => rest,
            None => return false,
        },
    };
    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
}

/// Lowercase, without the `*` or `:` a label wears, and with single spaces.
fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| c == '*' || c == ':' || c.is_whitespace())
        .to_lowercase()
}

/// A field `fillForm` can reach by label: a fillable node or a group of radios.
struct Field<'a> {
    node: &'a SnapshotNode,
    radios: Vec<&'a SnapshotNode>,
}

fn radios<'a>(node: &'a SnapshotNode, out: &mut Vec<&'a SnapshotNode>) {
    for child in &node.children {
        if child.role == "radio" && child.node_ref.is_some() {
            out.push(child);
        }
        radios(child, out);
    }
}

fn collect<'a>(nodes: &'a [SnapshotNode], out: &mut Vec<Field<'a>>) {
    for node in nodes {
        if node.node_ref.is_some() && !node.name.is_empty() {
            if node.role == "group" || node.role == "radiogroup" {
                let mut found = Vec::new();
                radios(node, &mut found);
                if !found.is_empty() {
                    out.push(Field {
                        node,
                        radios: found,
                    });
                }
            } else if fillable(&node.role) {
                out.push(Field {
                    node,
                    radios: Vec::new(),
                });
            }
        }
        collect(&node.children, out);
    }
}

/// The items whose name is `want`, else those whose name holds it.
fn matching<'a, T>(items: &'a [T], name: impl Fn(&T) -> &str, want: &str) -> Vec<&'a T> {
    let want = norm(want);
    let exact: Vec<&T> = items.iter().filter(|i| norm(name(i)) == want).collect();
    if !exact.is_empty() {
        return exact;
    }
    items
        .iter()
        .filter(|i| holds_words(&norm(name(i)), &want))
        .collect()
}

/// Whether `want` is in `name` as whole words, so "any claims" is not in "how many
/// claims" and "year" is not in "5 years".
fn holds_words(name: &str, want: &str) -> bool {
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    !want.is_empty()
        && name.match_indices(want).any(|(at, _)| {
            edge(name[..at].chars().next_back()) && edge(name[at + want.len()..].chars().next())
        })
}

fn text(key: &str, value: &Value) -> Result<String, String> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Bool(_) | Value::Number(_) => Ok(value.to_string()),
        _ => Err(format!(
            "\"{key}\" takes text, true or false, an option or a number"
        )),
    }
}

fn names<T>(items: &[&T], name: impl Fn(&T) -> &str) -> String {
    items
        .iter()
        .map(|i| format!("\"{}\"", name(i)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn reference(node: &SnapshotNode) -> &str {
    node.node_ref.as_ref().map_or("", |r| r.0.as_str())
}

/// Resolves each `(key, value)` against the outline `nodes`, in order.
///
/// # Errors
/// A label that fits several fields, a radio option that is not in its group, or a
/// value that is not a scalar.
pub(super) fn resolve(nodes: &[SnapshotNode], pairs: &[(String, Value)]) -> Result<Plan, String> {
    let mut fields = Vec::new();
    collect(nodes, &mut fields);
    let mut plan = Plan::default();
    for (key, value) in pairs {
        let value = text(key, value)?;
        if is_ref(key) {
            plan.fields.push(json!({ "ref": key, "value": value }));
            continue;
        }
        let found = matching(&fields, |f| f.node.name.as_str(), key);
        let field = match found.as_slice() {
            [] => {
                plan.missing.push(key.clone());
                continue;
            }
            [one] => one,
            many => {
                return Err(format!(
                    "\"{key}\" fits {} fields: {}. Use more of the label or a ref",
                    many.len(),
                    names(many, |f| f.node.name.as_str())
                ));
            }
        };
        if field.radios.is_empty() {
            plan.fields
                .push(json!({ "ref": reference(field.node), "value": value }));
            continue;
        }
        let options = matching(&field.radios, |r| r.name.as_str(), &value);
        let [radio] = options.as_slice() else {
            let listed: Vec<&SnapshotNode> = field.radios.clone();
            return Err(format!(
                "\"{}\" has no single option \"{value}\". Its options: {}",
                field.node.name,
                names(&listed, |r| r.name.as_str())
            ));
        };
        plan.fields
            .push(json!({ "ref": reference(radio), "value": "true" }));
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tandem_core::NodeRef;

    fn n(role: &str, name: &str, r: &str, children: Vec<SnapshotNode>) -> SnapshotNode {
        SnapshotNode {
            node_ref: (!r.is_empty()).then(|| NodeRef(r.to_owned())),
            role: role.to_owned(),
            name: name.to_owned(),
            states: Vec::new(),
            value: None,
            url: None,
            options: Vec::new(),
            children,
        }
    }

    fn page() -> Vec<SnapshotNode> {
        vec![n(
            "form",
            "",
            "e1",
            vec![
                n("textbox", "Age", "e2", vec![]),
                n("combobox", "* Caller", "e3", vec![]),
                n(
                    "group",
                    "Any claims in the last 5 years?",
                    "e4",
                    vec![
                        n("radio", "No", "e5", vec![]),
                        n("radio", "Yes", "e6", vec![]),
                    ],
                ),
                n("combobox", "How many claims?", "e7", vec![]),
                n("checkbox", "Send me updates", "e8", vec![]),
                n("button", "Next", "e9", vec![]),
            ],
        )]
    }

    fn pairs(items: &[(&str, Value)]) -> Vec<(String, Value)> {
        items
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect()
    }

    #[test]
    fn labels_find_their_fields_in_order() {
        let plan = resolve(
            &page(),
            &pairs(&[
                ("caller", json!("Dana")),
                ("Age", json!(34)),
                ("Any claims", json!("yes")),
                ("updates", json!(false)),
                ("e7", json!("1")),
            ]),
        )
        .unwrap();
        assert_eq!(
            plan.fields,
            vec![
                json!({ "ref": "e3", "value": "Dana" }),
                json!({ "ref": "e2", "value": "34" }),
                json!({ "ref": "e6", "value": "true" }),
                json!({ "ref": "e8", "value": "false" }),
                json!({ "ref": "e7", "value": "1" }),
            ]
        );
        assert!(plan.missing.is_empty());
    }

    #[test]
    fn labels_not_on_the_page_are_skipped() {
        let plan = resolve(
            &page(),
            &pairs(&[("Cover type", json!("Comprehensive")), ("Age", json!("34"))]),
        )
        .unwrap();
        assert_eq!(plan.fields, vec![json!({ "ref": "e2", "value": "34" })]);
        assert_eq!(plan.missing, vec!["Cover type"]);
        // A word is no part of a longer one.
        let plan = resolve(&page(), &pairs(&[("Year", json!("2021"))])).unwrap();
        assert_eq!(plan.missing, vec!["Year"]);
        // A button is no field.
        let plan = resolve(&page(), &pairs(&[("Next", json!("x"))])).unwrap();
        assert_eq!(plan.missing, vec!["Next"]);
    }

    #[test]
    fn a_label_that_fits_two_fields_is_an_error() {
        let err = resolve(&page(), &pairs(&[("claims", json!("1"))])).unwrap_err();
        assert!(err.contains("fits 2 fields"), "{err}");
        assert!(err.contains("\"How many claims?\""), "{err}");
    }

    #[test]
    fn an_exact_label_beats_a_part() {
        let nodes = vec![
            n("textbox", "Name", "e1", vec![]),
            n("textbox", "Company name", "e2", vec![]),
        ];
        let plan = resolve(&nodes, &pairs(&[("name", json!("Ada"))])).unwrap();
        assert_eq!(plan.fields, vec![json!({ "ref": "e1", "value": "Ada" })]);
    }

    #[test]
    fn a_radio_group_needs_one_of_its_options() {
        let err = resolve(&page(), &pairs(&[("Any claims", json!("Maybe"))])).unwrap_err();
        assert!(err.contains("Its options: \"No\", \"Yes\""), "{err}");
        let err = resolve(&page(), &pairs(&[("Age", json!({ "x": 1 }))])).unwrap_err();
        assert!(err.contains("takes text"), "{err}");
    }

    #[test]
    fn refs_are_told_from_labels() {
        assert!(is_ref("e12"));
        assert!(is_ref("f2e7"));
        assert!(!is_ref("e"));
        assert!(!is_ref("Email"));
        assert!(!is_ref("f2"));
        assert!(!is_ref("fe3"));
    }
}
