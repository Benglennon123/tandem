//! Page JavaScript an agent runs in its tab.
//!
//! The human allows it per site the first time, see [`crate::guard`] and ADR 0037.

use serde_json::Value;
use tandem_core::evaluate::check_answer;
use tandem_core::{AgentId, Evaluate, LogEntry, TabId};
use tandem_engine::EngineError;

use crate::{Broker, BrokerError};

impl Broker {
    /// Runs `script` in a tab's page and returns its answer.
    ///
    /// # Errors
    /// Authorization errors, [`BrokerError::NeedsApproval`] or
    /// [`BrokerError::ScriptsRefused`] while the human has not allowed scripts on the
    /// site, an engine error, or an answer over the size limit.
    pub async fn evaluate(
        &self,
        agent: AgentId,
        tab: TabId,
        script: Evaluate,
    ) -> Result<Value, BrokerError> {
        self.authorize(agent, tab)?;
        self.check_script(agent, tab)?;
        self.record(agent, tab, LogEntry::Evaluate)?;
        let page = self.page(tab)?;
        let mut page = page.lock().await;
        let answer = page.evaluate(script).await?;
        check_answer(&answer).map_err(EngineError::Script)?;
        self.trail_read(tab, tandem_core::trail::Step::RanScript, None);
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use tandem_core::Script;

    use super::*;
    use crate::test_engine::Recorder;

    fn script(source: &str) -> Evaluate {
        Evaluate::new(Script::Expression(source.to_owned()), vec![]).unwrap()
    }

    #[tokio::test]
    async fn scripts_are_logged_and_only_for_the_owner() {
        let engine = Recorder::default();
        let calls = engine.calls();
        let broker = Broker::new()
            .with_backend(Arc::new(engine))
            .with_approvals(false);
        let (agent, other) = (AgentId::new(), AgentId::new());
        let tab = broker.open_tab(agent).await.unwrap();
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
        let broker = Broker::new()
            .with_backend(Arc::new(Recorder::default()))
            .with_approvals(false);
        let agent = AgentId::new();
        let tab = broker.open_tab(agent).await.unwrap();
        let big = "x".repeat(tandem_core::evaluate::MAX_ANSWER_BYTES);
        let err = broker.evaluate(agent, tab, script(&big)).await.unwrap_err();
        assert!(err.to_string().contains("return less"), "{err}");
    }
}
