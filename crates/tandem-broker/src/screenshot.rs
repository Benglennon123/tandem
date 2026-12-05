//! Screenshots of a tab, for pages the snapshot cannot read, such as a canvas.

use tandem_core::{AgentId, LogEntry, Screenshot, ScreenshotOptions, TabId};

use crate::{Broker, BrokerError};

impl Broker {
    /// Captures a tab's page as an image. With no tab, the agent's current one.
    ///
    /// # Errors
    /// [`BrokerError::NoTab`] when the agent left the tab out and has none,
    /// authorization errors, or an engine error.
    pub async fn screenshot(
        &self,
        agent: AgentId,
        tab: Option<TabId>,
        options: ScreenshotOptions,
    ) -> Result<Screenshot, BrokerError> {
        let tab = tab
            .or_else(|| self.current_tab(agent))
            .ok_or(BrokerError::NoTab)?;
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
        let mut page = self.agent_page(tab, crate::secrets::Reads::Shown).await?;
        let shot = page.screenshot(options).await?;
        self.trail_read(tab, step, None);
        self.use_tab(agent, tab);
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
            .screenshot(agent, Some(tab), ScreenshotOptions::default())
            .await
            .unwrap();
        assert_eq!(shot.mime, "image/jpeg");
        assert!(calls.lock().unwrap().contains(&"screenshot".to_owned()));
        let refused = broker
            .screenshot(other, Some(tab), ScreenshotOptions::default())
            .await;
        assert!(
            matches!(refused, Err(BrokerError::NotOwner { .. })),
            "{refused:?}"
        );
        let logged = broker.log().for_agent(agent);
        assert!(logged.iter().any(|r| r.entry == LogEntry::Screenshot));
    }

    #[tokio::test]
    async fn a_screenshot_with_no_tab_sees_the_current_one() {
        let broker = Broker::new().with_backend(Arc::new(Recorder::default()));
        let agent = AgentId::new();
        let none = broker
            .screenshot(agent, None, ScreenshotOptions::default())
            .await;
        assert!(matches!(none, Err(BrokerError::NoTab)), "{none:?}");

        let first = broker.open_tab(agent).await.unwrap();
        let _second = broker.open_tab(agent).await.unwrap();
        broker.use_tab(agent, first);
        broker
            .screenshot(agent, None, ScreenshotOptions::default())
            .await
            .unwrap();
        let logged = broker.log().for_agent(agent);
        let shot = logged
            .iter()
            .find(|r| r.entry == LogEntry::Screenshot)
            .unwrap();
        assert_eq!(shot.tab, first);
    }
}
