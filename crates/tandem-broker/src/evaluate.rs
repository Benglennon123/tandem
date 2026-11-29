//! Page JavaScript an agent runs in its tab.
//!
//! To do: guard rails, such as asking the human per site. It has none yet. See
//! `docs/architecture.md`, page JavaScript.

use serde_json::Value;
use tandem_core::evaluate::check_answer;
use tandem_core::{AgentId, Evaluate, LogEntry, TabId};
use tandem_engine::EngineError;

use crate::{Broker, BrokerError};

impl Broker {
    /// Runs `script` in a tab's page and returns its answer.
    ///
    /// # Errors
    /// Authorization errors, an engine error, or an answer over the size limit.
    pub async fn evaluate(
        &self,
        agent: AgentId,
        tab: TabId,
        script: Evaluate,
    ) -> Result<Value, BrokerError> {
        self.record(agent, tab, LogEntry::Evaluate)?;
        let page = self.page(tab)?;
        let mut page = page.lock().await;
        let answer = page.evaluate(script).await?;
        check_answer(&answer).map_err(EngineError::Script)?;
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use tandem_core::{EngineKind, Script};
    use tandem_session::SessionStore;

    use super::*;
    use crate::test_engine::Recorder;

    fn script(source: &str) -> Evaluate {
        Evaluate::new(Script::Expression(source.to_owned()), vec![]).unwrap()
    }

    #[tokio::test]
    async fn scripts_are_logged_and_only_for_the_owner() {
        let engine = Recorder::default();
        let calls = engine.calls();
        let broker = Broker::new(Arc::new(SessionStore::new())).with_backend(Arc::new(engine));
        let (agent, other) = (AgentId::new(), AgentId::new());
        let tab = broker.open_tab(agent, EngineKind::Cef).await.unwrap();
        let answer = broker.evaluate(agent, tab, script("document.title")).await;
        assert_eq!(answer.unwrap(), json!("document.title"));
        assert!(
            calls
                .lock()
                .unwrap()
                .contains(&"evaluate document.title".to_owned())
        );
        let refused = broker.evaluate(other, tab, script("1")).await;
        assert!(
            matches!(refused, Err(BrokerError::NotOwner { .. })),
            "{refused:?}"
        );
        let logged = broker.log().for_agent(agent);
        assert!(logged.iter().any(|r| r.entry == LogEntry::Evaluate));
    }

    #[tokio::test]
    async fn a_big_answer_fails() {
        let broker =
            Broker::new(Arc::new(SessionStore::new())).with_backend(Arc::new(Recorder::default()));
        let agent = AgentId::new();
        let tab = broker.open_tab(agent, EngineKind::Cef).await.unwrap();
        let big = "x".repeat(tandem_core::evaluate::MAX_ANSWER_BYTES);
        let err = broker.evaluate(agent, tab, script(&big)).await.unwrap_err();
        assert!(err.to_string().contains("return less"), "{err}");
    }
}
