//! A form's steps that are not shown yet, such as a wizard's later pages, listed under
//! a snapshot. The accessibility tree leaves hidden nodes out, so without this an
//! agent learns each step's labels only by reaching it, one turn per step.
//!
//! `collect.js` reads the DOM in the page. [`render`] is pure, so its tests run
//! without CEF.

use std::fmt::Write as _;

use serde::Deserialize;
use serde_json::Value;

/// The collector, run in the page's main frame as an expression.
pub(crate) const COLLECT: &str = include_str!("collect.js");

/// One step not shown yet.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Step {
    title: String,
    fields: Vec<Field>,
}

/// One of its fields.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Field {
    label: String,
    kind: String,
    options: Vec<String>,
}

/// The lines to add under a snapshot, or nothing when no form has a hidden step.
pub(crate) fn render(collected: &Value) -> String {
    let steps: Vec<Step> = serde_json::from_value(collected.clone()).unwrap_or_default();
    let steps: Vec<&Step> = steps.iter().filter(|s| !s.fields.is_empty()).collect();
    if steps.is_empty() {
        return String::new();
    }
    let mut out = String::from("form steps not shown yet:\n");
    for step in steps {
        let fields: Vec<String> = step
            .fields
            .iter()
            .map(|f| {
                if f.options.is_empty() {
                    format!("{} ({})", f.label, f.kind)
                } else {
                    format!("{} ({}: {})", f.label, f.kind, f.options.join(" | "))
                }
            })
            .collect();
        let _ = writeln!(out, "- \"{}\": {}", step.title, fields.join(", "));
    }
    out
}

#[cfg(all(feature = "cef", target_os = "macos"))]
mod run {
    use tandem_core::Evaluate;
    use tandem_core::evaluate::Script;

    use super::super::page::AgentPage;

    impl AgentPage {
        /// The lines for hidden form steps, or nothing. A page that fails the read
        /// gets nothing too, since the snapshot stands without it.
        pub(crate) async fn hidden_steps(&mut self) -> String {
            let Ok(script) =
                Evaluate::new(Script::Expression(super::COLLECT.to_owned()), Vec::new())
            else {
                return String::new();
            };
            match self.run_script(script).await {
                Ok(collected) => super::render(&collected),
                Err(e) => {
                    tracing::debug!(%e, "hidden form steps not read");
                    String::new()
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::render;

    #[test]
    fn hidden_steps_list_each_field_with_its_options() {
        let text = render(&json!([
            { "title": "Main driver", "fields": [
                { "label": "Age", "kind": "text" },
                { "label": "Any claims?", "kind": "radio", "options": ["No", "Yes"] }
            ] },
            { "title": "Review", "fields": [] },
            { "title": "Cover", "fields": [
                { "label": "Excess", "kind": "select", "options": ["$250", "$500"] }
            ] }
        ]));
        assert_eq!(
            text,
            "form steps not shown yet:\n\
             - \"Main driver\": Age (text), Any claims? (radio: No | Yes)\n\
             - \"Cover\": Excess (select: $250 | $500)\n"
        );
    }

    #[test]
    fn no_hidden_steps_adds_nothing() {
        assert_eq!(render(&json!([])), "");
        assert_eq!(render(&json!([{ "title": "Review", "fields": [] }])), "");
        assert_eq!(render(&json!("not a list")), "");
    }
}
