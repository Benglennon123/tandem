//! CEF backend: the visible Chromium tabs the human uses.
//!
//! Stub. Every call returns [`EngineError::Unsupported`]. The real implementation will:
//! - embed Chromium via cef-rs behind the `cef` feature, so default builds stay CEF free,
//! - point CEF's cookie manager at the shared `tandem-session` store,
//! - report human input on agent tabs to the broker as takeover events.

use async_trait::async_trait;
use tandem_core::{AxTree, EngineKind, SessionId};
use tandem_engine::{EngineBackend, EngineError, Page};
use url::Url;

/// Placeholder CEF engine.
#[derive(Debug, Default, Clone)]
pub struct CefEngine;

impl CefEngine {
    /// Creates the stub engine.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

fn unsupported() -> EngineError {
    EngineError::Unsupported {
        engine: EngineKind::Cef,
        what: "cef backend not built".to_owned(),
    }
}

#[async_trait]
impl EngineBackend for CefEngine {
    fn kind(&self) -> EngineKind {
        EngineKind::Cef
    }

    async fn open_page(&self, _session: SessionId) -> Result<Box<dyn Page>, EngineError> {
        Err(unsupported())
    }
}

/// Placeholder CEF page. Never constructed yet. Kept so the shape is visible.
#[derive(Debug, Default)]
pub struct CefPage {
    url: Option<Url>,
}

#[async_trait]
impl Page for CefPage {
    async fn navigate(&mut self, _url: &Url) -> Result<(), EngineError> {
        Err(unsupported())
    }

    fn url(&self) -> Option<&Url> {
        self.url.as_ref()
    }

    async fn accessibility_tree(&self) -> Result<AxTree, EngineError> {
        Err(unsupported())
    }

    async fn click(&mut self, _node_ref: u64) -> Result<(), EngineError> {
        Err(unsupported())
    }

    async fn type_text(&mut self, _node_ref: u64, _text: &str) -> Result<(), EngineError> {
        Err(unsupported())
    }
}
