//! [`EngineBackend`] implementation for the light engine.

use std::sync::Arc;

use async_trait::async_trait;
use tandem_core::{AxTree, EngineKind, SessionId};
use tandem_engine::{EngineBackend, EngineError, Page};
use tandem_session::SessionStore;
use url::Url;

use crate::dom::Document;

/// The light engine. Cheap to clone, one per process.
#[derive(Debug, Clone)]
pub struct LiteEngine {
    sessions: Arc<SessionStore>,
}

impl LiteEngine {
    /// Creates an engine that reads and writes cookies through `sessions`.
    #[must_use]
    pub fn new(sessions: Arc<SessionStore>) -> Self {
        Self { sessions }
    }
}

#[async_trait]
impl EngineBackend for LiteEngine {
    fn kind(&self) -> EngineKind {
        EngineKind::Lite
    }

    async fn open_page(&self, session: SessionId) -> Result<Box<dyn Page>, EngineError> {
        tracing::debug!(%session, "opening lite page");
        Ok(Box::new(LitePage {
            session,
            sessions: Arc::clone(&self.sessions),
            url: None,
            document: Document::new(),
        }))
    }
}

/// One page in the light engine.
#[derive(Debug)]
pub struct LitePage {
    session: SessionId,
    sessions: Arc<SessionStore>,
    url: Option<Url>,
    document: Document,
}

impl LitePage {
    fn unsupported(what: &str) -> EngineError {
        EngineError::Unsupported {
            engine: EngineKind::Lite,
            what: what.to_owned(),
        }
    }

    /// The session this page belongs to.
    #[must_use]
    pub fn session(&self) -> SessionId {
        self.session
    }
}

#[async_trait]
impl Page for LitePage {
    async fn navigate(&mut self, url: &Url) -> Result<(), EngineError> {
        let cookies = self
            .sessions
            .cookies_for(self.session, url)
            .map(|c| c.len())
            .unwrap_or(0);
        tracing::debug!(%url, cookies, "navigate requested");
        Err(Self::unsupported("network fetch"))
    }

    fn url(&self) -> Option<&Url> {
        self.url.as_ref()
    }

    async fn accessibility_tree(&self) -> Result<AxTree, EngineError> {
        Ok(crate::a11y::build(&self.document))
    }

    async fn click(&mut self, _node_ref: u64) -> Result<(), EngineError> {
        Err(Self::unsupported("click"))
    }

    async fn type_text(&mut self, _node_ref: u64, _text: &str) -> Result<(), EngineError> {
        Err(Self::unsupported("type"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn blank_page_has_empty_document_tree() {
        let engine = LiteEngine::new(Arc::new(SessionStore::new()));
        let page = engine.open_page(SessionId::new()).await.unwrap();
        let tree = page.accessibility_tree().await.unwrap();
        assert_eq!(tree.root.role, "document");
        assert!(tree.root.children.is_empty());
    }

    #[tokio::test]
    async fn unsupported_navigation_asks_for_escalation() {
        let engine = LiteEngine::new(Arc::new(SessionStore::new()));
        let mut page = engine.open_page(SessionId::new()).await.unwrap();
        let err = page
            .navigate(&Url::parse("https://example.com").unwrap())
            .await
            .unwrap_err();
        assert!(err.should_escalate());
    }
}
