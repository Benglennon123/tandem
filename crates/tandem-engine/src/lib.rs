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

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use tandem_core::{
    Action, ActionResult, EngineKind, HumanTab, NodeRef, Screenshot, ScreenshotOptions, SessionId,
    Snapshot, SnapshotOptions, TabId,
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
    #[error(
        "the target is covered by {by} \"{name}\"{}, so a click would land there.{} Close it or act on it first, then try again.",
        .at.as_ref().map(|r| format!(" [ref={r}]")).unwrap_or_default(),
        if .controls.is_empty() { String::new() } else { format!(" It holds {}.", .controls.join(", ")) }
    )]
    Obscured {
        /// Role of the covering node.
        by: String,
        /// Name of the covering node.
        name: String,
        /// The covering node's ref, when a snapshot would list it.
        at: Option<NodeRef>,
        /// Buttons and links inside it, as snapshot lines, so the agent can close it.
        controls: Vec<String>,
    },
    /// The page cannot take this action now, with why, in one line.
    #[error("{0}")]
    Refused(String),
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

/// Makes the [`Page`] for a page another page opened, once the broker has given it an
/// owner. Engines call it at once, on the thread that reported it.
pub type NewPage = Box<dyn FnOnce(PageOwner) -> Box<dyn Page> + Send>;

/// Something a page did on its own that the broker keeps track of.
pub enum PageReport {
    /// The page opened another page, such as a `window.open` popup or a
    /// `target=_blank` link. It keeps its opener. The broker registers it as a tab of
    /// the same agent.
    Opened {
        /// Where the new page is going, if known.
        url: Option<Url>,
        /// Makes its [`Page`].
        page: NewPage,
    },
    /// The page closed, as `window.close()` or the human closing its tab does.
    Closed,
    /// A download from the page started, moved on or ended.
    Download(DownloadNews),
}

impl std::fmt::Debug for PageReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Opened { url, .. } => f.debug_struct("Opened").field("url", url).finish(),
            Self::Closed => f.write_str("Closed"),
            Self::Download(news) => f.debug_tuple("Download").field(news).finish(),
        }
    }
}

/// One update on an agent's download. The file is in the profile's agent downloads
/// folder, see [`tandem_core::paths::agent_downloads_dir`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadNews {
    /// The engine's ID for the download. Unique while the app runs.
    pub key: u32,
    /// Where the file is saved.
    pub path: PathBuf,
    /// Where it stands.
    pub progress: DownloadProgress,
}

/// Where an agent's download stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadProgress {
    /// Bytes are still arriving.
    Running,
    /// The file is complete on disk.
    Done,
    /// It was cancelled, or the network or disk failed.
    Failed,
}

/// Receives [`PageReport`]s. Engines may call it from any thread, and it never blocks.
pub type ReportHook = Arc<dyn Fn(PageReport) + Send + Sync>;

/// The agent driving a page. The broker hands it to the page when the tab opens.
#[derive(Clone)]
pub struct PageOwner {
    /// The agent's name, shown to the human on prompts from this page.
    pub agent: String,
    /// Pauses the agent while the human answers a prompt.
    pub attention: AttentionHook,
    /// Tells the broker about popups, closing and downloads.
    pub report: ReportHook,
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

    /// The human's tabs an agent may take: tabs no agent holds, in normal windows only.
    async fn human_tabs(&self) -> Vec<HumanTab> {
        Vec::new()
    }

    /// Hands one of the human's tabs, `request.tab`, to an agent. The page stays where
    /// it is. Dropping the page gives the tab back to the human and never closes it.
    async fn take_page(&self, request: OpenPage) -> Result<Box<dyn Page>, EngineError> {
        let _ = request;
        Err(EngineError::Unsupported {
            engine: self.kind(),
            what: "take_tab".to_owned(),
        })
    }
}

/// One live page in an engine.
#[async_trait]
pub trait Page: Send + Sync {
    /// Runs one action, lets the page settle, and reports where it ended up.
    /// Variants the engine cannot do yet return [`EngineError::Unsupported`].
    async fn act(&mut self, action: Action) -> Result<ActionResult, EngineError>;

    /// Reads the page, as [`SnapshotOptions`] asks.
    async fn snapshot(&mut self, options: SnapshotOptions) -> Result<Snapshot, EngineError>;

    /// Captures the page as an image, as [`ScreenshotOptions`] asks.
    async fn screenshot(&mut self, options: ScreenshotOptions) -> Result<Screenshot, EngineError>;
}
