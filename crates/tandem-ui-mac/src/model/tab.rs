//! A tab as the chrome shows it: URL, title, favicon, loading state and its agent.

use std::sync::Arc;

use tandem_core::{Ask, Control, TabId};

use super::replay::Replay;
use super::trail::{Entry, Line, LineKind, Trail};
use crate::tokens::Rgb;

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
    /// The agent took this tab from the human. It keeps its place, and goes back to
    /// the human when the agent lets go, instead of closing.
    pub taken: bool,
    /// What was done in the tab so far.
    pub trail: Trail,
    /// A frame after each step, for the replay.
    pub replay: Replay,
    /// The agent finished or disconnected. The tab is the human's now, still open,
    /// with its trail and replay.
    pub done: bool,
    /// The human had the tab when the agent left, or used it since. No agent is
    /// offered it again.
    pub yours: bool,
    /// What the agent says it is doing, in one line. `None` until it says.
    pub task: Option<String>,
}

impl AgentTab {
    /// An agent tab for `name`, driven by the agent, with an empty trail.
    #[must_use]
    pub fn new(name: impl Into<String>, taken: bool) -> Self {
        Self {
            name: name.into(),
            control: Control::Agent,
            taken,
            trail: Trail::default(),
            replay: Replay::default(),
            done: false,
            yours: false,
            task: None,
        }
    }

    /// The agent left the tab and the human has not used it, so an agent may take it
    /// up again.
    #[must_use]
    pub fn left(&self) -> bool {
        self.done && !self.yours
    }

    /// Who the panel's action hands the tab to: the human while the agent works or
    /// waits for approval, the agent otherwise. `None` once the agent is done, as there is
    /// no one to hand it back to.
    #[must_use]
    pub fn pill_next(&self) -> Option<Control> {
        if self.done {
            return None;
        }
        Some(match self.control {
            // Taking over drops what waits for approval. The human acts instead.
            Control::Agent | Control::AwaitingApproval { .. } => Control::Human,
            Control::AwaitingHuman { .. } | Control::Human | Control::Kept => Control::Agent,
        })
    }

    /// Who the panel's second button gives the tab to: the human, kept, so the agent
    /// cannot take it back, or on a kept tab the human, unlocked. `None` once the
    /// agent is done.
    #[must_use]
    pub fn pill_keep(&self) -> Option<Control> {
        if self.done {
            return None;
        }
        Some(match self.control {
            Control::Kept => Control::Human,
            _ => Control::Kept,
        })
    }

    /// The ask the human has yet to answer, if the tab waits on one. Answered, it
    /// closes at once, though the tab waits until the broker says the action ran.
    #[must_use]
    pub fn open_ask(&self) -> Option<&Ask> {
        let Control::AwaitingApproval { ask } = &self.control else {
            return None;
        };
        let answered = matches!(self.trail.last(), Some(Entry::Answered { .. }));
        (!self.done && !answered).then_some(ask)
    }

    /// The trail's lines for the panel, oldest first. `working` marks the latest
    /// step in the accent. An open ask marks its line as waiting.
    #[must_use]
    pub fn lines(&self, working: bool) -> Vec<Line> {
        let mut lines = self.trail.lines(&self.name, working);
        let asking =
            self.open_ask().is_some() && matches!(self.trail.last(), Some(Entry::Approval(_)));
        if asking && let Some(last) = lines.last_mut() {
            last.kind = LineKind::Waiting;
        }
        lines
    }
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
    /// The color the page shows beside its row, once it reported one.
    pub page_color: Option<Rgb>,
    /// Pinned tabs only: the page it was pinned on. "Back to pinned page" returns here.
    pub pinned_url: Option<String>,
}

impl Tab {
    /// True for a tab an agent opened, which sits in the agent group. A tab an agent
    /// took from the human stays where the human had it.
    #[must_use]
    pub fn in_agent_group(&self) -> bool {
        self.agent.as_ref().is_some_and(|a| !a.taken)
    }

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
            page_color: None,
            pinned_url: None,
        }
    }

    /// True for a pinned tab that has navigated away from the page it was pinned on.
    /// A changed fragment or trailing slash still counts as the same page.
    #[must_use]
    pub fn left_pinned_page(&self) -> bool {
        self.pinned_url
            .as_deref()
            .is_some_and(|pinned| !same_page(pinned, &self.url))
    }

    /// True when a link the human clicks here, to `url`, should open in a new tab.
    /// Pinned tabs and Essentials are start points: links that leave the page open
    /// beside them, so the start page stays put. A link back to the pinned page, or
    /// to the page itself, loads here. An agent's clicks always stay in its tab.
    #[must_use]
    pub fn opens_link_in_new_tab(&self, url: &str) -> bool {
        let Some(pinned) = self.pinned_url.as_deref() else {
            return false;
        };
        self.agent.is_none()
            && (url.starts_with("https://") || url.starts_with("http://"))
            && !same_page(pinned, url)
            && !same_page(&self.url, url)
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

    /// A stand-in letter from the title first, for tiles of one site that must
    /// read apart. Falls back to [`Tab::badge`].
    #[must_use]
    pub fn title_badge(&self) -> char {
        self.title
            .chars()
            .find(|c| c.is_alphanumeric())
            .map_or_else(|| self.badge(), |c| c.to_uppercase().next().unwrap_or(c))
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

/// True when two URLs name the same page, ignoring the fragment and a trailing slash.
pub(super) fn same_page(a: &str, b: &str) -> bool {
    fn key(url: &str) -> &str {
        let url = url.split('#').next().unwrap_or(url);
        url.strip_suffix('/').unwrap_or(url)
    }
    key(a) == key(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_page_ignores_fragment_and_trailing_slash() {
        assert!(same_page("https://a.test/", "https://a.test"));
        assert!(same_page("https://a.test/x#top", "https://a.test/x"));
        assert!(!same_page("https://a.test/x", "https://a.test/y"));
    }

    #[test]
    fn title_badges_tell_pages_of_one_site_apart() {
        let issues = Tab::new("https://github.com/a/b/issues", "Issues · a/b");
        let pulls = Tab::new("https://github.com/a/b/pulls", "pull requests");
        assert_eq!((issues.badge(), pulls.badge()), ('G', 'G'));
        assert_eq!((issues.title_badge(), pulls.title_badge()), ('I', 'P'));
        assert_eq!(Tab::new("https://github.com/", "").title_badge(), 'G');
    }

    #[test]
    fn only_pinned_tabs_leave_their_page() {
        let mut t = Tab::new("https://mail.test/inbox", "Inbox");
        assert!(!t.left_pinned_page());
        t.pinned_url = Some("https://mail.test/inbox".into());
        assert!(!t.left_pinned_page());
        t.url = "https://mail.test/inbox#msg".into();
        assert!(!t.left_pinned_page());
        t.url = "https://mail.test/settings".into();
        assert!(t.left_pinned_page());
    }

    #[test]
    fn start_points_open_links_that_leave_in_a_new_tab() {
        let mut t = Tab::new("https://mail.test/inbox", "Inbox");
        assert!(
            !t.opens_link_in_new_tab("https://mail.test/msg/1"),
            "not pinned"
        );
        t.pinned_url = Some("https://mail.test/inbox".into());
        assert!(t.opens_link_in_new_tab("https://mail.test/msg/1"));
        assert!(t.opens_link_in_new_tab("https://other.test/"));
        assert!(!t.opens_link_in_new_tab("https://mail.test/inbox/"), "home");
        assert!(
            !t.opens_link_in_new_tab("https://mail.test/inbox#top"),
            "fragment"
        );
        assert!(!t.opens_link_in_new_tab("about:blank"));
        t.url = "https://mail.test/login".into();
        assert!(
            !t.opens_link_in_new_tab("https://mail.test/login"),
            "same page"
        );
        t.agent = Some(AgentTab::new("claude", false));
        assert!(!t.opens_link_in_new_tab("https://mail.test/msg/1"), "agent");
    }

    #[test]
    fn the_second_button_keeps_the_tab_or_unlocks_it() {
        let mut agent = AgentTab::new("claude", false);
        assert_eq!(agent.pill_keep(), Some(Control::Kept));
        agent.control = Control::Human;
        assert_eq!(agent.pill_keep(), Some(Control::Kept));
        agent.control = Control::Kept;
        assert_eq!(agent.pill_keep(), Some(Control::Human));
        assert_eq!(agent.pill_next(), Some(Control::Agent));
        agent.done = true;
        assert_eq!(agent.pill_keep(), None);
    }
}
