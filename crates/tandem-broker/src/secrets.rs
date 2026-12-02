//! Passwords the human filled stay the human's. See ADR 0050.
//!
//! A tab changes hands when an agent takes it from the human, and when the human hands
//! it back after a sign-in or a takeover. While the human had it, they or their
//! password manager may have filled a password field. Before the agent's next call on
//! the page, its password fields are emptied, so no script, snapshot or screenshot of
//! the agent's can read one.
//!
//! A script is the only way to read a field's value directly. If clearing fails, a
//! script waits until a later call clears the page. Other calls go ahead, since a
//! snapshot never shows a password field's value and a screenshot shows dots.

use tandem_core::TabId;
use tandem_engine::Page;
use tokio::sync::OwnedMutexGuard;

use crate::{Broker, BrokerError};

/// What the agent's call can do with a password still on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reads {
    /// It runs the agent's own script, which could read a field's value.
    Values,
    /// It acts, or reads the page the way a person would see it.
    Shown,
}

impl Broker {
    /// Locks a tab's page for an agent's call, first clearing its password fields if
    /// the agent gained control since the last call.
    pub(crate) async fn agent_page(
        &self,
        tab: TabId,
        reads: Reads,
    ) -> Result<OwnedMutexGuard<Box<dyn Page>>, BrokerError> {
        let mut page = self.page(tab)?.lock_owned().await;
        let due = self.state().tabs.get(&tab).is_some_and(|e| e.scrub);
        if !due {
            return Ok(page);
        }
        match page.clear_secrets().await {
            Ok(()) => {
                if let Some(entry) = self.state().tabs.get_mut(&tab) {
                    entry.scrub = false;
                }
                tracing::debug!(%tab, "cleared password fields before the agent's call");
            }
            Err(error) if reads == Reads::Values => {
                tracing::info!(%tab, %error, "script refused. password fields not cleared yet");
                return Err(BrokerError::Engine(error));
            }
            Err(error) => {
                tracing::debug!(%tab, %error, "password fields not cleared yet. will try again");
            }
        }
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tandem_core::{AgentId, SnapshotOptions};

    use crate::test_engine::Recorder;
    use crate::{Broker, BrokerError};

    fn broker() -> (Broker, crate::test_engine::Calls) {
        let engine = Recorder::default();
        let calls = engine.calls();
        (Broker::new().with_backend(Arc::new(engine)), calls)
    }

    fn clears(calls: &crate::test_engine::Calls) -> usize {
        calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| *c == "clear_secrets")
            .count()
    }

    async fn look(b: &Broker, agent: AgentId, tab: tandem_core::TabId) {
        b.snapshot(agent, tab, SnapshotOptions::default())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_tab_the_agent_opened_is_never_cleared() {
        let (b, calls) = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        look(&b, agent, tab).await;
        assert_eq!(clears(&calls), 0);
    }

    #[tokio::test]
    async fn handing_back_clears_once_before_the_next_call() {
        let (b, calls) = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.request_human(agent, tab, "sign in").unwrap();
        b.hand_back(tab).unwrap();
        look(&b, agent, tab).await;
        look(&b, agent, tab).await;
        assert_eq!(clears(&calls), 1);
        let order: Vec<String> = calls.lock().unwrap().clone();
        let clear = order.iter().position(|c| c == "clear_secrets").unwrap();
        let first_look = order.iter().position(|c| c == "snapshot").unwrap();
        assert!(clear < first_look, "{order:?}");
    }

    #[tokio::test]
    async fn the_agent_taking_back_its_request_clears_too() {
        let (b, calls) = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.request_human(agent, tab, "sign in").unwrap();
        b.agent_hand_back(agent, tab).unwrap();
        look(&b, agent, tab).await;
        assert_eq!(clears(&calls), 1);
    }

    #[tokio::test]
    async fn a_takeover_handed_back_clears() {
        let (b, calls) = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.human_takeover(tab).unwrap();
        assert!(matches!(
            b.snapshot(agent, tab, SnapshotOptions::default()).await,
            Err(BrokerError::Paused { .. })
        ));
        b.hand_back(tab).unwrap();
        look(&b, agent, tab).await;
        assert_eq!(clears(&calls), 1);
    }
}
