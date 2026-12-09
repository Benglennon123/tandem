//! Screenshots of a tab, for pages the snapshot cannot read, such as a canvas.

use tandem_core::{AgentId, LogEntry, Screenshot, ScreenshotOptions, TabId};

use crate::secrets::{By, Reads};
use crate::{Broker, BrokerError};

impl Broker {
    /// Captures a tab's page as an image.
    ///
    /// # Errors
    /// Authorization errors, or an engine error.
    pub async fn screenshot(
        &self,
        agent: AgentId,
        tab: TabId,
        options: ScreenshotOptions,
    ) -> Result<Screenshot, BrokerError> {
        self.record(agent, tab, LogEntry::Screenshot)?;
        let step = self.look_step(
            tab,
            crate::trail::Look {
                root: options.node_ref.as_ref(),
                shot: true,
                full: options.full_page,
                ..crate::trail::Look::default()
            },
        );
        let mut page = self.agent_page(By::Agent(agent), tab, Reads::Shown).await?;
        let shot = page.screenshot(options).await?;
        self.trail_read(tab, step, None);
        Ok(shot)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::test_engine::Recorder;

    #[tokio::test]
    async fn screenshots_are_logged_and_only_for_the_owner() {
        let engine = Recorder::default();
        let calls = engine.calls();
        let broker = Broker::new().with_backend(Arc::new(engine));
        let (agent, other) = (AgentId::new(), AgentId::new());
        let tab = broker.open_tab(agent).await.unwrap();
        let shot = broker
            .screenshot(agent, tab, ScreenshotOptions::default())
            .await
            .unwrap();
        assert_eq!(shot.mime, "image/jpeg");
        assert!(calls.lock().unwrap().contains(&"screenshot".to_owned()));
        let refused = broker
            .screenshot(other, tab, ScreenshotOptions::default())
            .await;
        assert!(
            matches!(refused, Err(BrokerError::NotOwner { .. })),
            "{refused:?}"
        );
        let logged = broker.log().for_agent(agent);
        assert!(logged.iter().any(|r| r.entry == LogEntry::Screenshot));
    }
}
