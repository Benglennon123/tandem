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

    /// Replaces the page with a parsed HTML document, as if it had been loaded from `url`.
    ///
    /// Scripts are not run yet. That is the V8 step.
    pub fn load_html(&mut self, url: Url, html: &str) {
        self.document = crate::parse::parse_document(html);
        tracing::debug!(%url, nodes = self.document.len(), "html loaded");
        self.url = Some(url);
    }

    /// Body of a `data:` URL, or `Unsupported` if it is not HTML.
    fn decode_data_url(url: &Url) -> Result<String, EngineError> {
        let invalid = |reason: String| EngineError::Navigation {
            url: url.clone(),
            reason,
        };
        let data = data_url::DataUrl::process(url.as_str())
            .map_err(|e| invalid(format!("bad data url: {e:?}")))?;
        if !data.mime_type().matches("text", "html") {
            return Err(Self::unsupported("non-html data url"));
        }
        let (bytes, _fragment) = data
            .decode_to_vec()
            .map_err(|e| invalid(format!("bad base64: {e:?}")))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

#[async_trait]
impl Page for LitePage {
    async fn navigate(&mut self, url: &Url) -> Result<(), EngineError> {
        // Pages that need no network load here. Everything else waits for `net`.
        if url.as_str() == "about:blank" {
            self.load_html(url.clone(), "");
            return Ok(());
        }
        if url.scheme() == "data" {
            let html = Self::decode_data_url(url)?;
            self.load_html(url.clone(), &html);
            return Ok(());
        }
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

    async fn page() -> Box<dyn Page> {
        LiteEngine::new(Arc::new(SessionStore::new()))
            .open_page(SessionId::new())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn data_url_loads_and_parses() {
        let mut page = page().await;
        let url = Url::parse("data:text/html,<h1>Hi</h1><a href=%22/x%22>Go</a>").unwrap();
        page.navigate(&url).await.unwrap();
        assert_eq!(page.url(), Some(&url));
        let tree = page.accessibility_tree().await.unwrap();
        let got: Vec<_> = tree
            .root
            .children
            .iter()
            .map(|n| (n.role.as_str(), n.name.as_deref()))
            .collect();
        assert_eq!(got, [("heading", Some("Hi")), ("link", Some("Go"))]);
    }

    #[tokio::test]
    async fn base64_data_url_and_about_blank() {
        let mut page = page().await;
        // "<button>OK</button>"
        let url = Url::parse("data:text/html;base64,PGJ1dHRvbj5PSzwvYnV0dG9uPg==").unwrap();
        page.navigate(&url).await.unwrap();
        let tree = page.accessibility_tree().await.unwrap();
        assert_eq!(tree.root.children[0].role, "button");

        page.navigate(&Url::parse("about:blank").unwrap())
            .await
            .unwrap();
        let tree = page.accessibility_tree().await.unwrap();
        assert!(tree.root.children.is_empty());
    }

    #[tokio::test]
    async fn non_html_data_url_escalates() {
        let mut page = page().await;
        let url = Url::parse("data:image/png;base64,AAAA").unwrap();
        let err = page.navigate(&url).await.unwrap_err();
        assert!(err.should_escalate());
        assert_eq!(page.url(), None);
    }
}
