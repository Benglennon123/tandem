//! The engine boundary.
//!
//! The broker talks to engines only through [`EngineBackend`] and [`Page`]. That keeps the
//! light engine, CEF and any later engine (Servo, for example) swappable.
//!
//! Rules for implementors:
//! - Cookies and storage live in `tandem-session`, never inside the engine. This is what
//!   makes escalation from the light engine to CEF possible.
//! - Return [`EngineError::Unsupported`] for anything the engine cannot do. The broker
//!   treats that as a signal to escalate, not as a failure.

use std::sync::Arc;

use async_trait::async_trait;
use tandem_core::{AxTree, EngineKind, SessionId};
use url::Url;

/// Errors an engine can return.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    /// The engine cannot handle this page or action. The broker may escalate.
    #[error("unsupported by {engine:?} engine: {what}")]
    Unsupported {
        /// Engine that refused.
        engine: EngineKind,
        /// What it could not do.
        what: String,
    },
    /// Loading the page failed.
    #[error("navigation to {url} failed: {reason}")]
    Navigation {
        /// Target URL.
        url: Url,
        /// Human readable cause.
        reason: String,
    },
    /// Page script threw or the runtime failed.
    #[error("script error: {0}")]
    Script(String),
    /// The page was closed.
    #[error("page closed")]
    Closed,
}

impl EngineError {
    /// True if the broker should try a heavier engine instead.
    #[must_use]
    pub fn should_escalate(&self) -> bool {
        matches!(self, EngineError::Unsupported { .. })
    }
}

/// A page's report that it needs the human, or no longer does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attention {
    /// The page shows a dialog or permission prompt only the human may answer.
    Needed {
        /// One short line saying why, for the agent and the chrome.
        reason: String,
    },
    /// The human answered, or the prompt went away.
    Resolved,
}

/// Receives [`Attention`] reports. Engines may call it from any thread.
pub type AttentionHook = Arc<dyn Fn(Attention) + Send + Sync>;

/// The agent driving a page. The broker hands it to the page when the tab opens.
#[derive(Clone)]
pub struct PageOwner {
    /// The agent's name, shown to the human on prompts from this page.
    pub agent: String,
    /// Pauses the agent while the human answers a prompt.
    pub attention: AttentionHook,
}

impl std::fmt::Debug for PageOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageOwner")
            .field("agent", &self.agent)
            .finish_non_exhaustive()
    }
}

/// A factory for pages. One instance per engine, shared by the broker.
#[async_trait]
pub trait EngineBackend: Send + Sync {
    /// Which engine this is.
    fn kind(&self) -> EngineKind;

    /// Opens a blank page bound to a session's cookies and storage.
    async fn open_page(&self, session: SessionId) -> Result<Box<dyn Page>, EngineError>;
}

/// One live page in an engine.
#[async_trait]
pub trait Page: Send + Sync {
    /// Loads a URL and waits until the page is ready for inspection.
    async fn navigate(&mut self, url: &Url) -> Result<(), EngineError>;

    /// The current URL, if anything is loaded.
    fn url(&self) -> Option<&Url>;

    /// Builds the accessibility tree for the current document.
    async fn accessibility_tree(&self) -> Result<AxTree, EngineError>;

    /// Clicks the node with this accessibility reference.
    async fn click(&mut self, node_ref: u64) -> Result<(), EngineError>;

    /// Types text into the node with this accessibility reference.
    async fn type_text(&mut self, node_ref: u64, text: &str) -> Result<(), EngineError>;

    /// Tells the page which agent drives it. Engines that can show dialogs or
    /// permission prompts name the agent on them and report [`Attention`] while the
    /// human answers. Others ignore it.
    fn set_owner(&mut self, _owner: PageOwner) {}
}
