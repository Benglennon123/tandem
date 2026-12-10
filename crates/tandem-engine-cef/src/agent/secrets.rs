//! Empties a page's password fields before an agent reads it. See ADR 0050.
//!
//! The broker asks for this each time an agent gains control of a tab the human had.
//! The script runs in the page's own world, the one an agent's scripts run in, and in
//! each cross-site frame's. It clears password fields in the document, in open shadow
//! roots and in same-origin frames, as the page would see a person clear them, so a
//! framework's copy of the value is emptied too. Chromium may have emptied a field
//! already, without telling the page, so an empty field is announced as well. It answers
//! how many it cleared, never what they held.
//!
//! A field the human revealed with "Show password" is a text field by now. It is known
//! from [`crate::password_memory`], or by a name that says password.

use serde_json::{Value, json};

/// How long the script may run in one frame, in milliseconds.
const TIMEOUT_MS: u32 = 2_000;

/// Clears every filled password field it can reach and answers how many.
const SCRIPT: &str = r#"(() => {
  const fields = 'input[type="password" i], input[autocomplete~="current-password" i], input[autocomplete~="new-password" i], ' +
    ["passw", "pwd"].flatMap((p) => ["name", "id"].map((a) => `input:is([type="text" i], :not([type]))[${a}*="${p}" i]`)).join(", ");
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  let cleared = 0;
  const walk = (root) => {
    for (const input of root.querySelectorAll(fields)) {
      const held = input.value !== "";
      if (held) setter.call(input, "");
      input.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
      input.dispatchEvent(new Event("change", { bubbles: true }));
      if (held) cleared += 1;
    }
    for (const el of root.querySelectorAll("*")) {
      if (el.shadowRoot) walk(el.shadowRoot);
      if (el.tagName === "IFRAME" || el.tagName === "FRAME") {
        try {
          if (el.contentDocument) walk(el.contentDocument);
        } catch {}
      }
    }
  };
  walk(document);
  return cleared;
})()"#;

/// The `Runtime.evaluate` parameters that clear one frame.
pub(crate) fn params() -> Value {
    json!({
        "expression": SCRIPT,
        "returnByValue": true,
        "timeout": TIMEOUT_MS,
    })
}

/// How many fields one frame cleared, from its `Runtime.evaluate` reply.
pub(crate) fn cleared(reply: &Value) -> Result<u64, tandem_engine::EngineError> {
    let answer = super::evaluate::answer(reply)?;
    Ok(answer.as_u64().unwrap_or(0))
}

#[cfg(all(feature = "cef", target_os = "macos"))]
mod run {
    use tandem_engine::EngineError;

    use super::super::page::AgentPage;

    impl AgentPage {
        /// Empties password fields in the page and in each cross-site frame. Fails if
        /// a dialog holds the page or the page's own frame cannot run the script. A
        /// frame that fails is logged and skipped, since an agent's script cannot reach
        /// into a cross-site frame.
        pub(crate) async fn clear_password_fields(&mut self) -> Result<(), EngineError> {
            self.blocked().await?;
            let devtools = self.devtools().await?;
            let reply = devtools.call("Runtime.evaluate", super::params()).await?;
            let mut total = super::cleared(&reply)?;
            for target in self.frame_targets().await? {
                let frame = devtools.at(Some(target.session.clone()));
                match frame.call("Runtime.evaluate", super::params()).await {
                    Ok(reply) => total += super::cleared(&reply).unwrap_or(0),
                    Err(error) => tracing::debug!(%error, "frame not cleared of passwords"),
                }
            }
            total += crate::password_memory::browser::clear(&self.browser).await?;
            tracing::debug!(cleared = total, "password fields cleared");
            let given = self.let_go_of_logins().await?;
            let document = self.document().await?;
            if total > 0 || given {
                self.held_password = Some(document.clone());
            }
            // The page's script may hold a copy no field shows. See `fresh`. Remembered
            // by document, so a load that failed or was cut short is tried again though
            // the fields are empty by then.
            if self.held_password.as_ref() == Some(&document) {
                if let Err(error) = self.load_fresh().await
                    && self.document().await? == document
                {
                    return Err(error);
                }
                // The load may have put the old document in the back/forward cache.
                self.let_go_of_logins().await?;
                tracing::info!("page that held a password loaded again");
            }
            self.held_password = None;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_answers_a_count_by_value() {
        let p = params();
        assert_eq!(p["returnByValue"], true);
        let expression = p["expression"].as_str().unwrap();
        assert!(expression.contains(r#"input[type="password" i]"#));
        assert!(expression.contains("shadowRoot"));
        assert!(expression.contains("contentDocument"));
        assert!(!expression.contains("console"), "never logs what it clears");
        assert!(
            !expression.contains("continue"),
            "a field Chromium emptied is still announced to the page"
        );
    }

    #[test]
    fn a_reply_reads_as_a_count() {
        let reply = json!({ "result": { "type": "number", "value": 2 } });
        assert_eq!(cleared(&reply).unwrap(), 2);
        let threw = json!({
            "result": { "type": "object" },
            "exceptionDetails": { "text": "Uncaught", "exception": { "description": "Error: no" } }
        });
        assert!(cleared(&threw).is_err());
    }
}
