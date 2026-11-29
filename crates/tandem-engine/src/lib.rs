//! The engine boundary.
//!
//! The broker talks to engines only through [`EngineBackend`] and [`Page`]. That keeps the
//! broker free of Chromium. A page does everything through [`Page::act`] and
//! [`Page::snapshot`], with plain `tandem-core` types. See ADR 0027.
//!
//! Rules for implementors:
//! - Cookies and storage live in `tandem-session`, never inside the engine.
//! - Return [`EngineError::Unsupported`] for anything the engine cannot do yet.
//! - Protocol details, such as DevTools JSON, stay inside the engine crate.

use std::sync::Arc;

use async_trait::async_trait;
use tandem_core::{
    Action, ActionResult, EngineKind, NodeRef, SessionId, Snapshot, SnapshotOptions, TabId,
};
use url::Url;

/// Errors an engine can return.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    /// The engine cannot handle this page or action yet.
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
    /// The node this ref pointed to is gone.
    #[error("ref {0} is gone. Take a new snapshot.")]
    StaleRef(NodeRef),
    /// Something covers the target, so a click would land on it instead.
    #[error("the target is covered by {by} \"{name}\". Close or scroll past it first.")]
    Obscured {
        /// Role of the covering node.
        by: String,
        /// Name of the covering node.
        name: String,
    },
    /// The page did not reach the state asked for in time.
    #[error("timed out waiting for {0}")]
    Timeout(String),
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

/// What the broker asks for when an agent opens a tab.
#[derive(Debug, Clone)]
pub struct OpenPage {
    /// The broker's ID for the tab. The app shows the page under it.
    pub tab: TabId,
    /// The session whose cookies and storage the page uses.
    pub session: SessionId,
    /// The agent driving the page. Dialogs and permission prompts name it, and report
    /// [`Attention`] while the human answers.
    pub owner: PageOwner,
}

/// A factory for pages. One instance per engine, shared by the broker.
#[async_trait]
pub trait EngineBackend: Send + Sync {
    /// Which engine this is.
    fn kind(&self) -> EngineKind;

    /// Opens a blank page for an agent. Dropping the page closes it.
    async fn open_page(&self, request: OpenPage) -> Result<Box<dyn Page>, EngineError>;
}

/// One live page in an engine.
#[async_trait]
pub trait Page: Send + Sync {
    /// Runs one action, lets the page settle, and reports where it ended up.
    /// Variants the engine cannot do yet return [`EngineError::Unsupported`].
    async fn act(&mut self, action: Action) -> Result<ActionResult, EngineError>;

    /// Reads the page, as [`SnapshotOptions`] asks.
    async fn snapshot(&mut self, options: SnapshotOptions) -> Result<Snapshot, EngineError>;
}
