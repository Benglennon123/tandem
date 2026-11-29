//! Picking an option of a custom combobox, listbox or radio group by its name.
//!
//! The options come from `Accessibility.queryAXTree`. A name matches exactly first,
//! ignoring case and spacing. Otherwise the one option whose name starts with, then
//! contains, the wanted text.

use serde_json::Value;

/// An option on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Choice {
    /// Its `backendDOMNodeId`.
    pub(crate) backend: i64,
    /// Its accessible name.
    pub(crate) name: String,
}

/// What [`pick`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Picked {
    /// This option.
    One(i64),
    /// No option, or more than one, fits. One short line for the agent.
    Refused(String),
}

/// The options in a `queryAXTree` reply, ignored nodes left out.
pub(crate) fn choices(reply: &Value) -> Vec<Choice> {
    let Some(nodes) = reply.get("nodes").and_then(Value::as_array) else {
        return Vec::new();
    };
    nodes
        .iter()
        .filter(|n| n.get("ignored").and_then(Value::as_bool) != Some(true))
        .filter_map(|n| {
            Some(Choice {
                backend: n.get("backendDOMNodeId")?.as_i64()?,
                name: n
                    .pointer("/name/value")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            })
        })
        .collect()
}

fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The option named `wanted`.
pub(crate) fn pick(choices: &[Choice], wanted: &str) -> Picked {
    let want = norm(wanted);
    let names: Vec<String> = choices.iter().map(|c| norm(&c.name)).collect();
    let tests: [&dyn Fn(&str) -> bool; 3] = [&|n| n == want, &|n| n.starts_with(&want), &|n| {
        n.contains(&want)
    }];
    for test in tests {
        let mut found = choices.iter().zip(&names).filter(|(_, n)| test(n));
        match (found.next(), found.next()) {
            (Some((c, _)), None) => return Picked::One(c.backend),
            (Some(_), Some(_)) => {
                return Picked::Refused(format!(
                    "more than one option fits {wanted:?}: {}. Pass the full name",
                    list(choices)
                ));
            }
            _ => {}
        }
    }
    if choices.is_empty() {
        return Picked::Refused(format!("no option {wanted:?}. No options are showing"));
    }
    Picked::Refused(format!("no option {wanted:?}. Options: {}", list(choices)))
}

fn list(choices: &[Choice]) -> String {
    let mut out = choices
        .iter()
        .take(20)
        .map(|c| format!("{:?}", c.name))
        .collect::<Vec<_>>()
        .join(", ");
    if choices.len() > 20 {
        out.push_str(&format!(" and {} more", choices.len() - 20));
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn some(names: &[&str]) -> Vec<Choice> {
        names
            .iter()
            .zip(1..)
            .map(|(n, i)| Choice {
                backend: i,
                name: (*n).to_owned(),
            })
            .collect()
    }

    #[test]
    fn choices_read_from_the_ax_query() {
        let reply = json!({ "nodes": [
            { "backendDOMNodeId": 7, "name": { "value": "Portland PWM" } },
            { "backendDOMNodeId": 8, "ignored": true, "name": { "value": "x" } },
            { "name": { "value": "no node" } },
        ] });
        assert_eq!(
            choices(&reply),
            [Choice {
                backend: 7,
                name: "Portland PWM".into()
            }]
        );
    }

    #[test]
    fn exact_beats_prefix_beats_contains() {
        let c = some(&["Portland PDX", "Portland PWM", "Port"]);
        assert_eq!(pick(&c, "port"), Picked::One(3));
        assert_eq!(pick(&c, "portland  pwm"), Picked::One(2));
        assert_eq!(pick(&c, "PWM"), Picked::One(2));
        assert!(matches!(pick(&c, "Portland"), Picked::Refused(s) if s.contains("more than one")));
    }

    #[test]
    fn no_match_lists_the_options() {
        let c = some(&["Red", "Blue"]);
        assert_eq!(
            pick(&c, "Mauve"),
            Picked::Refused(r#"no option "Mauve". Options: "Red", "Blue""#.into())
        );
        assert!(matches!(pick(&[], "x"), Picked::Refused(s) if s.contains("No options")));
    }
}
