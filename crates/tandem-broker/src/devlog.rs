//! A tab's console messages and requests, for an agent that checks what broke. The
//! engine keeps them. Only the tab's owner reads them, an agent tab or one it took,
//! never a private window's. See ADR 0058.

use tandem_core::trail::Step;
use tandem_core::{AgentId, DevLog, DevLogQuery, LogEntry, TabId};

use crate::secrets::{By, Reads};
use crate::{Broker, BrokerError};

impl Broker {
    /// Reads a tab's console messages and requests, as `query` asks.
    ///
    /// # Errors
    /// Authorization errors, or an engine error.
    pub async fn dev_log(
        &self,
        agent: AgentId,
        tab: TabId,
        query: DevLogQuery,
    ) -> Result<DevLog, BrokerError> {
        self.record(agent, tab, LogEntry::DevLog)?;
        let mut page = self.agent_page(By::Agent(agent), tab, Reads::Shown).await?;
        let log = page.dev_log(query).await?;
        self.trail_read(tab, Step::ReadLogs, None);
        Ok(log)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::test_engine::Recorder;

    #[tokio::test]
    async fn only_the_owner_reads_a_tabs_log() {
        let engine = Recorder::default();
        let calls = engine.calls();
        let broker = Broker::new().with_backend(Arc::new(engine));
        let (agent, other) = (AgentId::new(), AgentId::new());
        let tab = broker.open_tab(agent).await.unwrap();
        let log = broker
            .dev_log(agent, tab, DevLogQuery::default())
            .await
            .unwrap();
        assert_eq!(log.console, vec!["error: boom (/app.js:1)"]);
        assert!(calls.lock().unwrap().contains(&"dev_log Load".to_owned()));
        let refused = broker.dev_log(other, tab, DevLogQuery::default()).await;
        assert!(
            matches!(refused, Err(BrokerError::NotOwner { .. })),
            "{refused:?}"
        );
        let logged = broker.log().for_agent(agent);
        assert!(logged.iter().any(|r| r.entry == LogEntry::DevLog));
    }
}
