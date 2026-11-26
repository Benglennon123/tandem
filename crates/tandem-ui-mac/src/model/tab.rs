//! A tab as the chrome shows it: URL, title, favicon, loading state and its agent.

use std::sync::Arc;

use tandem_core::{Control, TabId};

/// Loading and history state, as the page reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NavState {
    /// The page is loading.
    pub loading: bool,
    /// History has a page to go back to.
    pub can_go_back: bool,
    /// History has a page to go forward to.
    pub can_go_forward: bool,
}

/// The agent that owns a tab, and who drives it right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTab {
    /// The agent's display name.
    pub name: String,
    /// Who controls the tab, as the broker reports it.
    pub control: Control,
}

/// Whether a tab makes sound, as the page reports it, and whether the human muted it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TabAudio {
    /// The page is playing sound, muted or not.
    pub playing: bool,
    /// The human muted the tab.
    pub muted: bool,
}

impl TabAudio {
    /// True when the row should show its speaker: sound is playing, or the tab is muted.
    #[must_use]
    pub fn shown(self) -> bool {
        self.playing || self.muted
    }
}

/// One tab as the chrome knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    /// Same ID the broker uses, so chrome and broker agree on tabs.
    pub id: TabId,
    /// Current URL.
    pub url: String,
    /// Page title. Empty until the page reports one.
    pub title: String,
    /// Loading and history state.
    pub nav: NavState,
    /// The owning agent, for tabs an agent opened.
    pub agent: Option<AgentTab>,
    /// The site's icon as PNG bytes, once the page reports one.
    pub favicon: Option<Arc<[u8]>>,
    /// Sound playing in the tab, and whether it is muted.
    pub audio: TabAudio,
}

impl Tab {
    /// Creates a tab with a fresh ID.
    #[must_use]
    pub fn new(url: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: TabId::new(),
            url: url.into(),
            title: title.into(),
            nav: NavState::default(),
            agent: None,
            favicon: None,
            audio: TabAudio::default(),
        }
    }

    /// True when the tab has no real page yet: no URL or `about:blank`.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.url.is_empty() || self.url == "about:blank"
    }

    /// True for an `https` page.
    #[must_use]
    pub fn is_secure(&self) -> bool {
        self.url.starts_with("https://")
    }

    /// Short address for the sidebar's address bar: the host, or nothing for a blank tab.
    #[must_use]
    pub fn address_label(&self) -> String {
        if self.is_blank() {
            String::new()
        } else {
            self.host()
        }
    }

    /// Host of the URL, or the whole URL when it has no host.
    #[must_use]
    pub fn host(&self) -> String {
        url::Url::parse(&self.url)
            .ok()
            .and_then(|u| {
                u.host_str()
                    .map(|h| h.trim_start_matches("www.").to_owned())
            })
            .unwrap_or_else(|| self.url.clone())
    }

    /// Title to show. Falls back to the host while the page has no title.
    #[must_use]
    pub fn display_title(&self) -> String {
        if self.title.trim().is_empty() {
            self.host()
        } else {
            self.title.clone()
        }
    }

    /// One letter used as a stand-in favicon.
    #[must_use]
    pub fn badge(&self) -> char {
        self.host()
            .chars()
            .chain(self.title.chars())
            .find(|c| c.is_alphanumeric())
            .map_or('•', |c| c.to_uppercase().next().unwrap_or(c))
    }
}

/// Host of a URL, if it has one. Used to tell when a tab moves to another site.
pub(super) fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
}
