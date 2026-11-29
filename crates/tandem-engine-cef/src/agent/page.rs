//! The CEF side of an agent's page.

use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tandem_core::{Action, ActionResult, EngineKind, Snapshot, SnapshotOptions};
use tandem_engine::{EngineError, Page, PageOwner};
use tokio::sync::broadcast;
use url::Url;

use super::navigation::{self, Started};
use crate::embed::BrowserHandle;
use crate::embed::devtools::DevTools;

/// How long a navigation may take before the agent hears it timed out.
const LOAD_TIMEOUT: Duration = Duration::from_secs(30);

fn unsupported(what: &str) -> EngineError {
    EngineError::Unsupported {
        engine: EngineKind::Cef,
        what: what.to_owned(),
    }
}

/// An agent's page in the chrome.
#[derive(Debug)]
pub struct AgentPage {
    browser: BrowserHandle,
    devtools: Option<DevTools>,
    /// `Page.enable` and lifecycle events are on.
    page_events_on: bool,
}

impl AgentPage {
    /// Wraps the browser of an agent's tab. Its dialogs and permission prompts name
    /// `owner`, and pause the agent while the human answers.
    #[must_use]
    pub fn new(browser: BrowserHandle, owner: PageOwner) -> Self {
        browser.set_owner(owner);
        Self {
            browser,
            devtools: None,
            page_events_on: false,
        }
    }

    /// The page's DevTools, attached on first use.
    pub(crate) async fn devtools(&mut self) -> Result<DevTools, EngineError> {
        if let Some(devtools) = &self.devtools {
            return Ok(devtools.clone());
        }
        let devtools = DevTools::attach(self.browser.clone()).await?;
        self.devtools = Some(devtools.clone());
        Ok(devtools)
    }

    /// The page's DevTools, with page and lifecycle events on.
    async fn page_events(&mut self) -> Result<DevTools, EngineError> {
        let devtools = self.devtools().await?;
        if !self.page_events_on {
            devtools.call("Page.enable", Value::Null).await?;
            devtools
                .call("Page.setLifecycleEventsEnabled", json!({ "enabled": true }))
                .await?;
            self.page_events_on = true;
        }
        Ok(devtools)
    }

    /// Loads `url` and waits for its document's `load`.
    async fn navigate(&mut self, url: Url) -> Result<ActionResult, EngineError> {
        let devtools = self.page_events().await?;
        // Subscribe first: the load can fire before the reply is read.
        let mut events = devtools.events()?;
        let reply = devtools
            .call("Page.navigate", json!({ "url": url.as_str() }))
            .await?;
        match navigation::started(&reply) {
            Started::Failed(reason) => return Err(EngineError::Navigation { url, reason }),
            Started::Done => {}
            Started::Document { frame, loader } => {
                let loaded = async {
                    loop {
                        match events.recv().await {
                            Ok(event)
                                if navigation::is_load(
                                    &event.method,
                                    &event.params,
                                    &frame,
                                    &loader,
                                ) =>
                            {
                                return Ok(());
                            }
                            Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                            Err(broadcast::error::RecvError::Closed) => {
                                return Err(EngineError::Closed);
                            }
                        }
                    }
                };
                tokio::time::timeout(LOAD_TIMEOUT, loaded)
                    .await
                    .map_err(|_| EngineError::Timeout(format!("{url} to load")))??;
            }
        }
        self.result().await
    }

    /// Where the page is now, from its history's current entry.
    async fn result(&mut self) -> Result<ActionResult, EngineError> {
        let history = self
            .devtools()
            .await?
            .call("Page.getNavigationHistory", Value::Null)
            .await?;
        let (url, title) = navigation::current_entry(&history);
        Ok(ActionResult::at(EngineKind::Cef, url, title))
    }
}

#[async_trait]
impl Page for AgentPage {
    async fn act(&mut self, action: Action) -> Result<ActionResult, EngineError> {
        match action {
            Action::Navigate { url } => self.navigate(url).await,
            other => Err(unsupported(other.name())),
        }
    }

    async fn snapshot(&mut self, _options: SnapshotOptions) -> Result<Snapshot, EngineError> {
        Err(unsupported("snapshot"))
    }
}
