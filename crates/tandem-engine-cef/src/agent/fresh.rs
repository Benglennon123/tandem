//! Loads a page again when a tab changes hands and the document may hold what must not
//! cross: a password for an agent, or an agent's script for the human. See ADR 0073.
//!
//! Emptying a field does not reach a copy the page's own script made, and an agent's
//! script runs on until its document goes. A new document has neither. It is asked for
//! by address, never as a reload, so a form the human sent is not sent again.

use serde_json::{Value, json};
use url::Url;

/// Answers whether the human may sign in on this page: it has a password field, or a
/// field for a username or a one-time code, as the first step of a sign-in has.
const SIGN_IN: &str = r#"(() => {
  const fields = 'input[type="password" i], input[autocomplete~="username" i], input[autocomplete~="current-password" i], input[autocomplete~="new-password" i], input[autocomplete~="one-time-code" i]';
  const has = (root) => {
    if (root.querySelector(fields)) return true;
    for (const el of root.querySelectorAll("*")) {
      if (el.shadowRoot && has(el.shadowRoot)) return true;
      if (el.tagName === "IFRAME" || el.tagName === "FRAME") {
        try {
          if (el.contentDocument && has(el.contentDocument)) return true;
        } catch {}
      }
    }
    return false;
  };
  return has(document);
})()"#;

/// The `Runtime.evaluate` parameters that ask one frame whether it is a sign-in.
fn sign_in_params() -> Value {
    json!({ "expression": SIGN_IN, "returnByValue": true, "timeout": 2_000 })
}

/// Whether the password manager gave the page a login, from a `Tandem.setPasswords`
/// reply. A CEF without the patch knows no such call and gave none.
fn was_given(reply: &Value) -> bool {
    reply.get("given").and_then(Value::as_bool).unwrap_or(false)
}

/// The addresses that load `url` as a new document. Going to an address with a
/// fragment can stay in the same document, so that takes two steps. Empty for a page
/// that is not on the web, which is left as it is.
fn steps(url: &Url) -> Vec<Url> {
    if !matches!(url.scheme(), "http" | "https") {
        return Vec::new();
    }
    let mut plain = url.clone();
    plain.set_fragment(None);
    if plain == *url {
        vec![plain]
    } else {
        vec![plain, url.clone()]
    }
}

#[cfg(all(feature = "cef", target_os = "macos"))]
mod run {
    use serde_json::{Value, json};
    use tandem_engine::EngineError;

    use super::super::navigation;
    use super::super::page::AgentPage;
    use crate::sign_in_guard::browser as sign_in_guard;

    /// How often to look whether the new document is there.
    const POLL: std::time::Duration = std::time::Duration::from_millis(50);

    impl AgentPage {
        /// The loader of the main frame's document. It changes with each document.
        pub(crate) async fn document(&mut self) -> Result<String, EngineError> {
            let devtools = self.devtools().await?;
            let tree = devtools.call("Page.getFrameTree", Value::Null).await?;
            navigation::main_document(&tree)
                .map(|(_, loader)| loader)
                .ok_or(EngineError::Closed)
        }

        /// Remembers that an agent's script runs in the document shown now, here and
        /// in the page's renderer. See [`crate::sign_in_guard`].
        pub(crate) async fn note_script(&mut self) -> Result<(), EngineError> {
            let document = Some(self.document().await?);
            if self.scripted != document {
                sign_in_guard::scripted(&self.browser);
                self.scripted = document;
            }
            Ok(())
        }

        /// Takes back every login the password manager gave the tab, and drops the pages
        /// kept for going back, which hold what was typed or ran in them. Answers whether
        /// the page shown now was given a login. The tab is an agent's, so the password
        /// manager is off in it already.
        pub(crate) async fn let_go_of_logins(&mut self) -> Result<bool, EngineError> {
            let devtools = self.devtools().await?;
            let reply = devtools
                .call("Tandem.setPasswords", json!({ "enabled": false }))
                .await;
            match reply {
                Ok(reply) => Ok(super::was_given(&reply)),
                Err(EngineError::Closed) => Err(EngineError::Closed),
                Err(error) => {
                    tracing::debug!(%error, "this CEF gives no logins");
                    Ok(false)
                }
            }
        }

        /// Loads the page's address as a new document.
        pub(crate) async fn load_fresh(&mut self) -> Result<(), EngineError> {
            let devtools = self.devtools().await?;
            let history = devtools
                .call("Page.getNavigationHistory", Value::Null)
                .await?;
            let url = navigation::current_entry(&history)
                .0
                .ok_or(EngineError::Closed)?;
            for step in super::steps(&url) {
                self.navigate(step).await?;
            }
            Ok(())
        }

        /// Rids the tab of what the agent ran in it: the tailor it tried, which would run
        /// on each next load, the pages kept for going back, and the page shown now if
        /// the human may sign in there.
        pub(crate) async fn shed_agent_scripts(&mut self) -> Result<(), EngineError> {
            if !self.previews.is_empty() {
                // A preview also ran in documents loaded since it was tried.
                self.note_script().await?;
            }
            sign_in_guard::look(&self.browser);
            self.remove_previews().await?;
            self.shed_document().await?;
            // Last, since the load may have kept the old document.
            self.let_go_of_logins().await?;
            Ok(())
        }

        /// Loads the page again if an agent's script ran in its document and the human
        /// may sign in there. A sign-in that shows up later is the guard's to catch.
        async fn shed_document(&mut self) -> Result<(), EngineError> {
            let Some(scripted) = self.scripted.clone() else {
                return Ok(());
            };
            if self.document().await? != scripted {
                self.scripted = None;
                return Ok(());
            }
            let devtools = self.devtools().await?;
            let mut sessions = vec![devtools.clone()];
            for target in self.frame_targets().await? {
                sessions.push(devtools.at(Some(target.session.clone())));
            }
            let mut sign_in = false;
            for session in sessions {
                // A frame that cannot say is treated as a sign-in.
                let reply = session
                    .call("Runtime.evaluate", super::sign_in_params())
                    .await;
                sign_in |= reply
                    .and_then(|r| super::super::evaluate::answer(&r))
                    .map_or(true, |a| a.as_bool().unwrap_or(true));
            }
            if sign_in {
                sign_in_guard::load_again(&self.browser);
                // The broker bounds the wait.
                while self.document().await? == scripted {
                    tokio::time::sleep(POLL).await;
                }
                self.scripted = None;
                tracing::info!("sign-in page loaded again without the agent's script");
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps_of(url: &str) -> Vec<String> {
        steps(&Url::parse(url).unwrap())
            .into_iter()
            .map(String::from)
            .collect()
    }

    #[test]
    fn an_address_with_a_fragment_takes_two_steps() {
        assert_eq!(steps_of("https://a.example/x"), ["https://a.example/x"]);
        assert_eq!(
            steps_of("https://a.example/#/inbox"),
            ["https://a.example/", "https://a.example/#/inbox"]
        );
        assert!(steps_of("about:blank").is_empty());
    }

    #[test]
    fn a_login_given_reads_from_the_reply() {
        assert!(was_given(&json!({ "passwords": false, "given": true })));
        assert!(!was_given(&json!({ "passwords": false })));
    }

    #[test]
    fn the_first_step_of_a_sign_in_counts() {
        let p = sign_in_params();
        let expression = p["expression"].as_str().unwrap();
        assert!(expression.contains("username"));
        assert!(expression.contains("one-time-code"));
    }
}
