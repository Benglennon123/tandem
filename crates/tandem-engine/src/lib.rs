//! The engine boundary.
//!
//! The broker talks to engines only through [`EngineBackend`] and [`Page`]. That keeps the
//! broker free of Chromium. A page does everything through [`Page::act`] and
//! [`Page::snapshot`], with plain `tandem-core` types.
//!
//! Rules for implementors:
//! - Return [`EngineError::Unsupported`] for anything the engine cannot do yet.
//! - Protocol details, such as DevTools JSON, stay inside the engine crate.

mod hold;

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;
use tandem_core::{
    Action, ActionResult, Evaluate, HumanTab, NodeRef, Screenshot, ScreenshotOptions, Snapshot,
    SnapshotOptions, TabId,
};
use url::Url;

pub use hold::HumanHold;

/// Errors an engine can return.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    /// The engine cannot handle this page or action yet.
    #[error("unsupported by the engine: {what}")]
    Unsupported {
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
    #[error("the target is covered by {by} \"{name}\"{inside}. Close or scroll past it first.")]
    Obscured {
        /// Role of the covering node.
        by: String,
        /// Name of the covering node.
        name: String,
        /// Its ref and the controls inside it, such as `[ref=e30], with link "No
        /// thanks" [ref=e35]`, or empty.
        inside: String,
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
    /// The page waits on a prompt only the human may answer, such as a JavaScript
    /// dialog. The agent pauses until [`Attention::Resolved`].
    Needed {
        /// One short line saying why, for the agent and the chrome.
        reason: String,
    },
    /// The human answered, or the prompt went away.
    Resolved,
    /// The page asked the human for something it does not wait on, such as a site
    /// permission. The agent keeps the tab and reads `note` in its next result. No
    /// [`Attention::Resolved`] follows.
    Asked {
        /// One line for the agent.
        note: String,
    },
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
    /// Whether the human has the tab.
    pub hold: HumanHold,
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
    /// The agent driving the page. Dialogs and permission prompts name it, and report
    /// [`Attention`] while the human answers.
    pub owner: PageOwner,
}

/// A factory for pages. One instance, shared by the broker.
#[async_trait]
pub trait EngineBackend: Send + Sync {
    /// Opens a blank page for an agent. Dropping the page hands its tab to the human,
    /// still open. [`EngineBackend::close_page`] closes it.
    async fn open_page(&self, request: OpenPage) -> Result<Box<dyn Page>, EngineError>;

    /// Closes the tab of a page an agent opened, because the agent asked to. Call it
    /// before dropping the page. A taken tab is never closed.
    ///
    /// # Errors
    /// [`EngineError::Unsupported`] if the engine cannot close tabs.
    fn close_page(&self, tab: TabId) -> Result<(), EngineError> {
        let _ = tab;
        Err(EngineError::Unsupported {
            what: "close_tab".to_owned(),
        })
    }

    /// The human's tabs an agent may take: tabs no agent holds, in normal windows only.
    async fn human_tabs(&self) -> Vec<HumanTab> {
        Vec::new()
    }

    /// Hands one of the human's tabs, `request.tab`, to an agent. The page stays where
    /// it is. Dropping the page gives the tab back to the human and never closes it.
    async fn take_page(&self, request: OpenPage) -> Result<Box<dyn Page>, EngineError> {
        let _ = request;
        Err(EngineError::Unsupported {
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

    /// Runs agent JavaScript in the page and returns its answer as JSON.
    async fn evaluate(&mut self, script: Evaluate) -> Result<Value, EngineError>;

    /// Runs agent JavaScript only as far as it reads. `None` when the script tried to
    /// change the page, start a request or go on after the call, or when the engine
    /// cannot tell. Nothing it did is left behind then, so it can run again with
    /// [`Page::evaluate`].
    async fn read(&mut self, _script: Evaluate) -> Result<Option<Value>, EngineError> {
        Ok(None)
    }

    /// Empties every password field in the page, in every frame, as the page sees a
    /// human clear it. The broker calls it before an agent's first call each time an
    /// agent gains control, so a password the human or their password manager filled
    /// is never the agent's to read. The default fails, so a page that
    /// wraps another and forgets to pass this on refuses agent scripts rather than
    /// leave a password readable.
    async fn clear_secrets(&mut self) -> Result<(), EngineError> {
        Err(EngineError::Unsupported {
            what: "clear_secrets".to_owned(),
        })
    }

    /// Loads the page again if an agent's script ran in its document and the human may
    /// sign in there, so no script of the agent's sees what the human types. The broker
    /// calls it when the human gains control. A sign-in that shows up later is the
    /// engine's to catch, when its field takes focus.
    async fn shed_scripts(&mut self) -> Result<(), EngineError> {
        Err(EngineError::Unsupported {
            what: "shed_scripts".to_owned(),
        })
    }

    /// Whether the page looks signed in, judged from its cookies on this Mac. Only
    /// the yes or no is returned, never the site or a cookie. For usage telemetry.
    async fn signed_in(&mut self) -> Result<bool, EngineError> {
        Err(EngineError::Unsupported {
            what: "signed_in".to_owned(),
        })
    }

    /// The page's console messages and requests, as `query` asks. The engine keeps
    /// them from the first time an agent drives the page.
    async fn dev_log(
        &mut self,
        query: tandem_core::DevLogQuery,
    ) -> Result<tandem_core::DevLog, EngineError> {
        let _ = query;
        Err(EngineError::Unsupported {
            what: "dev_log".to_owned(),
        })
    }

    /// Captures the page after the last action, for the human's replay, marked
    /// where that action happened. Never handed to an agent.
    async fn frame(&mut self) -> Result<tandem_core::trail::Frame, EngineError> {
        Err(EngineError::Unsupported {
            what: "frame".to_owned(),
        })
    }

    /// Puts `tailor` on this page alone, now and on its loads, for an agent to check
    /// before it proposes it. `None` takes the preview off. Returns the errors its CSS
    /// or script raised.
    async fn preview_tailor(
        &mut self,
        tailor: Option<tandem_core::ActiveTailor>,
    ) -> Result<Vec<String>, EngineError> {
        let _ = tailor;
        Err(EngineError::Unsupported {
            what: "preview_tailor".to_owned(),
        })
    }
}
