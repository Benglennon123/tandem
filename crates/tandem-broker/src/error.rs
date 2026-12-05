//! Broker errors.

use std::path::PathBuf;

use tandem_core::{AgentId, TabId};
use tandem_engine::EngineError;

/// Errors returned by the broker.
#[derive(Debug, thiserror::Error)]
pub enum BrokerError {
    /// No tab with this ID.
    #[error("unknown tab {0}")]
    UnknownTab(TabId),
    /// The tab belongs to another agent.
    #[error("tab {tab} is owned by {owner}, not {agent}")]
    NotOwner {
        /// Tab in question.
        tab: TabId,
        /// Actual owner.
        owner: AgentId,
        /// Agent that tried to act.
        agent: AgentId,
    },
    /// The human has control. The agent must wait.
    #[error("tab {tab} is paused: human has control")]
    Paused {
        /// Tab in question.
        tab: TabId,
    },
    /// The human paused this agent in every tab. See ADR 0050.
    #[error(
        "the human paused you. Nothing ran. End this run and tell the user. Try again once \
         they resume you"
    )]
    AgentPaused,
    /// The human stopped this agent. Every call fails from now on.
    #[error(
        "the human stopped you. Nothing ran, and nothing will on this connection. Tell the user"
    )]
    Stopped,
    /// No engine is registered.
    #[error("no engine registered")]
    NoBackend,
    /// The engine failed.
    #[error(transparent)]
    Engine(#[from] EngineError),
    /// No download of this agent has this ID.
    #[error("no download {0}. Download IDs come back in an action's `downloads`")]
    UnknownDownload(String),
    /// The download has not finished.
    #[error("download {0} is still running. Try again in a moment")]
    DownloadPending(String),
    /// The download was cancelled or failed.
    #[error("download {0} failed. Start it again")]
    DownloadFailed(String),
    /// The download is not text.
    #[error("download {id} is not text, so it cannot be read. Pass {} to uploadFile to send it on", path.display())]
    NotText {
        /// The download's ID.
        id: String,
        /// Where the file is.
        path: PathBuf,
    },
    /// The tab is the human's, taken by the agent. It can be given back, never closed.
    #[error("tab {0} is the human's tab. Give it back with releaseTab. It cannot be closed")]
    HumansTab(TabId),
    /// The agent tried to give back a tab it never took from the human.
    #[error("tab {0} was not taken from the human. Close it with closeTab")]
    NotTaken(TabId),
    /// The action cannot be undone, or runs a script on a new site. It waits for the
    /// human.
    #[error(
        "tab {tab} waits for the human to approve: {what}. Nothing ran yet. End this run and \
         tell the user. Once they answer, listTabs shows the tab back with \"agent\" and a note \
         saying what they chose"
    )]
    NeedsApproval {
        /// Tab in question.
        tab: TabId,
        /// The action in a few words.
        what: String,
    },
    /// The human does not let agents run scripts on this site.
    #[error("the human does not allow scripts on {site}. Use snapshot and the actions instead")]
    ScriptsRefused {
        /// The site.
        site: String,
    },
    /// A site rule could not be added, such as one too long or on a tab with no site.
    #[error("the rule was not saved: {0}")]
    SiteRule(String),
    /// An upload named a file outside the allowed folders, or no file.
    #[error(transparent)]
    Upload(#[from] crate::UploadRefused),
    /// Tailors are not on in this tandem.
    #[error("tailors are off in this tandem. The human turns them on")]
    TailorsOff,
    /// A tailor was refused, such as one with no site or no code.
    #[error("{0}")]
    Tailor(String),
    /// Page comments are not on in this tandem.
    #[error("comments are off in this tandem. The human turns them on")]
    CommentsOff,
    /// A comment call was refused, such as an unknown ID or empty text.
    #[error("{0}")]
    Comment(String),
    /// The download could not be read from disk.
    #[error("download {id} could not be read: {source}")]
    DownloadIo {
        /// The download's ID.
        id: String,
        /// Why.
        source: std::io::Error,
    },
}

impl BrokerError {
    /// Every code [`BrokerError::code`] can return.
    pub const CODES: [&'static str; 29] = [
        "unknown_tab",
        "not_owner",
        "paused",
        "agent_paused",
        "stopped",
        "no_backend",
        "engine_unsupported",
        "engine_navigation",
        "engine_script",
        "engine_closed",
        "stale_ref",
        "obscured",
        "timeout",
        "refused",
        "unknown_download",
        "download_pending",
        "download_failed",
        "not_text",
        "download_io",
        "upload_refused",
        "humans_tab",
        "not_taken",
        "needs_approval",
        "scripts_refused",
        "site_rule",
        "tailors_off",
        "tailor_refused",
        "comments_off",
        "comment_refused",
    ];

    /// A short fixed code for the kind of error, such as `paused`. Unlike the
    /// message, it never holds a URL or anything a page said.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownTab(_) => "unknown_tab",
            Self::NotOwner { .. } => "not_owner",
            Self::Paused { .. } => "paused",
            Self::AgentPaused => "agent_paused",
            Self::Stopped => "stopped",
            Self::NoBackend => "no_backend",
            Self::Engine(EngineError::Unsupported { .. }) => "engine_unsupported",
            Self::Engine(EngineError::Navigation { .. }) => "engine_navigation",
            Self::Engine(EngineError::Script(_)) => "engine_script",
            Self::Engine(EngineError::Closed) => "engine_closed",
            Self::Engine(EngineError::StaleRef(_)) => "stale_ref",
            Self::Engine(EngineError::Obscured { .. }) => "obscured",
            Self::Engine(EngineError::Timeout(_)) => "timeout",
            Self::Engine(EngineError::Refused(_)) => "refused",
            Self::UnknownDownload(_) => "unknown_download",
            Self::DownloadPending(_) => "download_pending",
            Self::DownloadFailed(_) => "download_failed",
            Self::NotText { .. } => "not_text",
            Self::DownloadIo { .. } => "download_io",
            Self::Upload(_) => "upload_refused",
            Self::HumansTab(_) => "humans_tab",
            Self::NotTaken(_) => "not_taken",
            Self::NeedsApproval { .. } => "needs_approval",
            Self::ScriptsRefused { .. } => "scripts_refused",
            Self::SiteRule(_) => "site_rule",
            Self::TailorsOff => "tailors_off",
            Self::Tailor(_) => "tailor_refused",
            Self::CommentsOff => "comments_off",
            Self::Comment(_) => "comment_refused",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_is_listed() {
        let tab = TabId::new();
        let errors = [
            BrokerError::UnknownTab(tab),
            BrokerError::NotOwner {
                tab,
                owner: AgentId::new(),
                agent: AgentId::new(),
            },
            BrokerError::Paused { tab },
            BrokerError::AgentPaused,
            BrokerError::Stopped,
            BrokerError::NoBackend,
            BrokerError::Engine(EngineError::Unsupported { what: "x".into() }),
            BrokerError::Engine(EngineError::Script("x".into())),
            BrokerError::Engine(EngineError::Closed),
            BrokerError::Engine(EngineError::StaleRef("e1".into())),
            BrokerError::Engine(EngineError::Obscured {
                by: "dialog".into(),
                name: "Cookies".into(),
                inside: String::new(),
            }),
            BrokerError::Engine(EngineError::Timeout("text".into())),
            BrokerError::Engine(EngineError::Refused("no".into())),
            BrokerError::Upload(crate::UploadRefused::NoPaths),
            BrokerError::HumansTab(tab),
            BrokerError::NotTaken(tab),
            BrokerError::NeedsApproval {
                tab,
                what: "click \"Send\"".into(),
            },
            BrokerError::ScriptsRefused {
                site: "mail.example".into(),
            },
            BrokerError::SiteRule("too long".into()),
            BrokerError::TailorsOff,
            BrokerError::CommentsOff,
            BrokerError::Comment("x".into()),
            BrokerError::Tailor("no".into()),
        ];
        for e in &errors {
            assert!(BrokerError::CODES.contains(&e.code()), "{e}");
        }
        assert_eq!(BrokerError::Paused { tab }.code(), "paused");
    }
}
