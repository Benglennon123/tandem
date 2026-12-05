//! Whether an agent's current tab looks signed in, for usage telemetry.
//!
//! The engine judges it from the page's cookies on this Mac and answers yes or no.
//! Nothing else about the page reaches the broker, and the broker logs nothing about
//! it. A tab the human holds is not looked at.

use std::time::Duration;

use tandem_core::AgentId;

use crate::Broker;

/// How long the lookup may take before it is given up.
const WAIT: Duration = Duration::from_secs(1);

impl Broker {
    /// Whether `agent`'s current tab looks signed in. None when the agent has no
    /// current tab, the human holds it, or the engine cannot tell in time.
    pub async fn signed_in(&self, agent: AgentId) -> Option<bool> {
        let tab = self.current_tab(agent)?;
        self.authorize(agent, tab).ok()?;
        let page = self.page(tab).ok()?;
        let looked = tokio::time::timeout(WAIT, async move {
            let mut page = page.lock_owned().await;
            page.signed_in().await
        })
        .await;
        looked.ok()?.ok()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tandem_core::AgentId;

    use crate::Broker;
    use crate::test_engine::Recorder;

    #[tokio::test]
    async fn an_engine_that_cannot_tell_says_nothing() {
        let b = Broker::new().with_backend(Arc::new(Recorder::default()));
        let agent = AgentId::new();
        assert_eq!(b.signed_in(agent).await, None);
        let _tab = b.open_tab(agent).await.unwrap();
        assert_eq!(b.signed_in(agent).await, None);
    }
}
