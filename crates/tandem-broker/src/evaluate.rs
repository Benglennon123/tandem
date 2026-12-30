//! Page JavaScript an agent runs in its tab.
//!
//! A script that only reads runs at once. For any other, the human allows it per site
//! the first time, see [`crate::guard`].

use std::time::Instant;

use serde_json::Value;
use tandem_core::evaluate::check_answer;
use tandem_core::trail::Step;
use tandem_core::{AgentId, Evaluate, LogEntry, TabId};
use tandem_engine::EngineError;

use crate::guard::reading;
use crate::secrets::{By, Reads};
use crate::trail::script;
use crate::{Broker, BrokerError};

impl Broker {
    /// Runs `script` in a tab's page and returns its answer.
    ///
    /// # Errors
    /// Authorization errors, [`BrokerError::NeedsApproval`],
    /// [`BrokerError::ScriptWaits`] or [`BrokerError::ScriptsRefused`] while the human has not allowed scripts on the
    /// site, an engine error, or an answer over the size limit.
    pub async fn evaluate(
        &self,
        agent: AgentId,
        tab: TabId,
        script: Evaluate,
    ) -> Result<Value, BrokerError> {
        self.authorize(agent, tab)?;
        if self.scripts_undecided(tab)
            && let Some(answer) = self.read_only(agent, tab, &script).await?
        {
            return Ok(answer);
        }
        self.check_script(agent, tab, Some(&script))?;
        self.record(agent, tab, LogEntry::Evaluate)?;
        let mut page = self
            .agent_page(By::Agent(agent), tab, Reads::Values)
            .await?;
        let started = Instant::now();
        let answer = page.evaluate(script::watched(&script)).await;
        let slow = started.elapsed().as_millis() >= script::SLOW_MS;
        // Stops the watcher even when the script failed. Its report is only for the
        // trail, so a failure here costs the agent nothing.
        let report = page.evaluate(script::end()).await.unwrap_or(Value::Null);
        let answer = answer?;
        // The human may have taken the tab, or one the script can reach, while it ran.
        // What it saw since is theirs.
        if let Some(tab) = crate::scripts::human_in_reach(&self.state().tabs, tab) {
            return Err(BrokerError::Paused { tab });
        }
        check_answer(&answer).map_err(EngineError::Script)?;
        let did = script::did(&report, &answer, slow);
        self.trail_read(tab, Step::Ran(did), None);
        Ok(answer)
    }

    /// The answer of a `script` that only reads the page, or `None` when the human must
    /// allow it first.
    async fn read_only(
        &self,
        agent: AgentId,
        tab: TabId,
        script: &Evaluate,
    ) -> Result<Option<Value>, BrokerError> {
        let mut page = self
            .agent_page(By::Agent(agent), tab, Reads::ValuesOnly)
            .await?;
        let started = Instant::now();
        let read = reading::read(&mut **page, script).await;
        let slow = started.elapsed().as_millis() >= script::SLOW_MS;
        // As for any script: what it saw since the human took the tab is theirs.
        if let Some(tab) = crate::scripts::human_in_reach(&self.state().tabs, tab) {
            return Err(BrokerError::Paused { tab });
        }
        let Some(answer) = read? else {
            return Ok(None);
        };
        self.record(agent, tab, LogEntry::Evaluate)?;
        check_answer(&answer).map_err(EngineError::Script)?;
        let did = script::did(&Value::Null, &answer, slow);
        self.trail_read(tab, Step::Ran(did), None);
        Ok(Some(answer))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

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
        // The recording engine answers with what it ran: the watcher, then the script.
        let answer = answer.unwrap();
        assert!(
            answer.as_str().unwrap().ends_with("\ndocument.title"),
            "{answer}"
        );
        let calls = calls.lock().unwrap().clone();
        let ran: Vec<&String> = calls.iter().filter(|c| c.starts_with("evaluate")).collect();
        assert_eq!(ran.len(), 2, "the script, then the watcher's report");
        assert!(ran[0].ends_with("\ndocument.title"));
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
