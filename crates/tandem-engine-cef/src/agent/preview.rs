//! An agent's tailor preview: the tailor on its own tab alone, now and on the tab's
//! loads, through `Page.addScriptToEvaluateOnNewDocument`. It uses the page scripts in
//! [`crate::tailors::script`] under their own key, so a preview never touches the
//! tailors the human approved. See ADR 0052.

use serde_json::{Value, json};
use tandem_core::tailor::ActiveTailor;

use crate::tailors::script::{self, PREVIEW_KEY};

/// The one source that puts `tailor` on a page: its sheet, then its script.
pub(crate) fn source(tailor: &ActiveTailor) -> String {
    script::for_page(PREVIEW_KEY, &[tailor], true).join("\n")
}

/// The `Runtime.evaluate` parameters that run `expression` and return its value.
pub(crate) fn evaluate(expression: &str) -> Value {
    json!({ "expression": expression, "returnByValue": true, "awaitPromise": false })
}

/// The errors in a reply to [`script::take_errors`], as lines.
pub(crate) fn errors(reply: &Value) -> Vec<String> {
    reply
        .get("result")
        .and_then(|r| r.get("value"))
        .and_then(Value::as_array)
        .map(|errors| {
            errors
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(all(feature = "cef", target_os = "macos"))]
mod run {
    use serde_json::{Value, json};
    use tandem_core::tailor::ActiveTailor;
    use tandem_engine::EngineError;

    use super::super::page::AgentPage;
    use crate::tailors::script::{self, PREVIEW_KEY};

    impl AgentPage {
        /// Keeps the last preview off the tab's next loads. The page shown now keeps it.
        pub(crate) async fn remove_previews(&mut self) -> Result<(), EngineError> {
            while let Some(identifier) = self.previews.last().cloned() {
                let params = json!({ "identifier": identifier });
                self.devtools()
                    .await?
                    .call("Page.removeScriptToEvaluateOnNewDocument", params)
                    .await?;
                self.previews.pop();
            }
            Ok(())
        }

        /// Puts `tailor` on the page, or takes the last preview off. Returns what its
        /// CSS or script raised.
        pub(crate) async fn preview(
            &mut self,
            tailor: Option<ActiveTailor>,
        ) -> Result<Vec<String>, EngineError> {
            self.blocked().await?;
            let devtools = self.devtools().await?;
            self.remove_previews().await?;
            devtools
                .call(
                    "Runtime.evaluate",
                    super::evaluate(&script::clear(PREVIEW_KEY)),
                )
                .await?;
            let Some(tailor) = tailor else {
                return Ok(Vec::new());
            };
            let source = super::source(&tailor);
            let added = devtools
                .call(
                    "Page.addScriptToEvaluateOnNewDocument",
                    json!({ "source": source }),
                )
                .await?;
            if let Some(id) = added.get("identifier").and_then(Value::as_str) {
                self.previews.push(id.to_owned());
            }
            devtools
                .call("Runtime.evaluate", super::evaluate(&source))
                .await?;
            let reply = devtools
                .call(
                    "Runtime.evaluate",
                    super::evaluate(&script::take_errors(PREVIEW_KEY)),
                )
                .await?;
            Ok(super::errors(&reply))
        }
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::tailor::{RunAt, SitePattern};

    use super::*;

    #[test]
    fn a_preview_clears_its_sheet_and_runs_its_script() {
        let tailor = ActiveTailor {
            id: "preview".to_owned(),
            name: "Hide Shorts".to_owned(),
            sites: vec![SitePattern::parse("www.youtube.com").unwrap()],
            css: "a{}".to_owned(),
            js: Some("go()".to_owned()),
            run_at: RunAt::Ready,
        };
        let source = source(&tailor);
        assert!(source.contains(r#"Symbol.for("tandem.tailors.preview")"#));
        assert!(!source.contains(r#"Symbol.for("tandem.tailors")"#));
        assert!(source.contains("\ngo()\n"));
        let reply =
            json!({ "result": { "value": ["Hide Shorts: ReferenceError: go is not defined"] } });
        assert_eq!(
            errors(&reply),
            ["Hide Shorts: ReferenceError: go is not defined"]
        );
        assert!(errors(&json!({})).is_empty());
    }
}
