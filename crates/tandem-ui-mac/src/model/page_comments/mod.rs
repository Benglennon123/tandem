//! Page comments in the chrome, as plain data. See ADR 0058.
//!
//! One tab per window can be in comment mode. While it is, the page highlights what
//! is under the pointer, a click opens a comment box on that element, and a card at
//! the page's top right lists the page's comments, then the rest of the site's. The
//! AppKit layer is `mac::controller::comments`. The engine draws the pins on the page,
//! with the colors [`pins`] picks.
//!
//! - [`rows`]: the list's rows and their words.
//! - [`pins`]: the pins on the page, numbered as the list is.
//! - [`handoff`]: the ready prompt and the Claude Code link a comment hands off with.
//! - [`place`]: where the comment box and the list sit over the page.

pub mod handoff;
pub mod pins;
pub mod place;
pub mod rows;

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

use tandem_core::comment::{Rect, Size, page_key};
use tandem_core::{Comment, TabId};

/// Whether the chrome offers comments. The shell sets it from `TANDEM_COMMENTS`.
static ENABLED: AtomicBool = AtomicBool::new(false);

/// Turns comments on or off in the chrome.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Whether the chrome offers comments.
#[must_use]
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Whether the human can comment on a page at `url`: comments are on and it is a
/// web page.
#[must_use]
pub fn can_comment(url: &str) -> bool {
    enabled() && page_key(url).is_some()
}

/// An element the human picked, waiting for their words.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    /// The element, such as `button "Pay now"`.
    pub label: String,
    /// Where it is in the viewport, in CSS pixels.
    pub view: Rect,
    /// The viewport, in CSS pixels.
    pub viewport: Size,
}

/// What the human can do to a comment from the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommentAction {
    /// Scroll to its element and outline it.
    Show,
    /// Mark it done.
    Done,
    /// Open it again.
    Reopen,
    /// Delete it.
    Delete,
    /// Copy a ready prompt for any agent.
    CopyPrompt,
    /// Open Claude Code with the prompt filled in.
    OpenInClaude,
}

/// Comment mode in one window.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PageComments {
    /// The tab in comment mode.
    on: Option<TabId>,
    /// The element picked, while its comment box shows.
    draft: Option<Draft>,
    /// The page the tab is on, as [`page_key`] gives it.
    page: String,
    /// The comments on the tab's site, oldest first.
    comments: Vec<Comment>,
    /// The comments whose element the page found, once it said.
    found: Option<HashSet<String>>,
    /// The comment whose element is outlined.
    selected: Option<String>,
}

impl PageComments {
    /// The tab in comment mode, if any.
    #[must_use]
    pub fn tab(&self) -> Option<TabId> {
        self.on
    }

    /// Whether `tab` is in comment mode.
    #[must_use]
    pub fn is_on(&self, tab: TabId) -> bool {
        self.on == Some(tab)
    }

    /// Turns comment mode on for `tab`. Returns the tab that was on before, which
    /// leaves the mode, if it was another.
    pub fn start(&mut self, tab: TabId) -> Option<TabId> {
        let before = self.on.filter(|t| *t != tab);
        if self.on != Some(tab) {
            *self = Self {
                on: Some(tab),
                ..Self::default()
            };
        }
        before
    }

    /// Leaves comment mode. Returns the tab that was in it.
    pub fn stop(&mut self) -> Option<TabId> {
        let tab = self.on.take();
        *self = Self::default();
        tab
    }

    /// The comment box, while one shows.
    #[must_use]
    pub fn draft(&self) -> Option<&Draft> {
        self.draft.as_ref()
    }

    /// The human picked an element in `tab`. Ignored if the tab left comment mode.
    pub fn picked(&mut self, tab: TabId, draft: Draft) -> bool {
        if self.on != Some(tab) {
            return false;
        }
        self.draft = Some(draft);
        true
    }

    /// The comment box closed, saved or not.
    pub fn close_draft(&mut self) -> Option<Draft> {
        self.draft.take()
    }

    /// The tab's page and its site's comments. A new page forgets what was found.
    pub fn set_comments(&mut self, url: &str, comments: Vec<Comment>) {
        let page = page_key(url).unwrap_or_default();
        if page != self.page {
            self.found = None;
            self.selected = None;
        }
        self.page = page;
        self.comments = comments;
    }

    /// The page said which comments' elements it found.
    pub fn set_found(&mut self, ids: Vec<String>) -> bool {
        let ids: HashSet<String> = ids.into_iter().collect();
        if self.found.as_ref() == Some(&ids) {
            return false;
        }
        self.found = Some(ids);
        true
    }

    /// Outlines one comment's element. `None` clears it.
    pub fn select(&mut self, id: Option<String>) {
        self.selected = id;
    }

    /// The comment whose element is outlined.
    #[must_use]
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// One of the site's comments.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Comment> {
        self.comments.iter().find(|c| c.id == id)
    }

    /// The comments on this page, oldest first, each with its number.
    pub fn on_page(&self) -> impl Iterator<Item = (usize, &Comment)> {
        self.comments
            .iter()
            .filter(|c| c.page == self.page)
            .enumerate()
            .map(|(i, c)| (i + 1, c))
    }

    /// The site's comments on other pages, open ones only.
    pub fn elsewhere(&self) -> impl Iterator<Item = &Comment> {
        self.comments
            .iter()
            .filter(|c| c.page != self.page && c.state.is_open())
    }

    /// Whether a comment on this page could not be found on it. Unknown until the
    /// page says, so nothing flashes as missing while it loads.
    #[must_use]
    pub fn missing(&self, comment: &Comment) -> bool {
        comment.state.is_open()
            && self
                .found
                .as_ref()
                .is_some_and(|found| !found.contains(&comment.id))
    }

    /// How many comments on this page are open.
    #[must_use]
    pub fn open_here(&self) -> usize {
        self.on_page().filter(|(_, c)| c.state.is_open()).count()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use tandem_core::comment::ElementTarget;
    use tandem_core::{CommentAuthor, CommentState};

    use super::*;

    pub(crate) fn comment(id: &str, url: &str, state: CommentState) -> Comment {
        Comment {
            id: id.into(),
            url: url.into(),
            page: page_key(url).unwrap(),
            title: String::new(),
            text: format!("text of {id}"),
            by: CommentAuthor::Human,
            target: ElementTarget {
                role: "button".into(),
                name: "Pay".into(),
                ..ElementTarget::default()
            },
            context: String::new(),
            viewport: Size::default(),
            screenshot: None,
            state,
            reply: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    fn draft() -> Draft {
        Draft {
            label: "button \"Pay\"".into(),
            view: Rect::default(),
            viewport: Size::default(),
        }
    }

    #[test]
    fn one_tab_at_a_time_is_in_comment_mode() {
        let (a, b) = (TabId::new(), TabId::new());
        let mut m = PageComments::default();
        assert_eq!(m.start(a), None);
        assert!(m.is_on(a));
        assert!(m.picked(a, draft()));
        assert_eq!(m.start(a), None, "starting again keeps the box");
        assert!(m.draft().is_some());
        assert_eq!(m.start(b), Some(a));
        assert!(m.draft().is_none());
        assert!(!m.picked(a, draft()), "a pick from the old tab is dropped");
        assert_eq!(m.stop(), Some(b));
        assert_eq!(m.tab(), None);
    }

    #[test]
    fn this_page_is_numbered_and_the_site_follows() {
        let mut m = PageComments::default();
        m.start(TabId::new());
        m.set_comments(
            "http://localhost:3000/cart?step=2",
            vec![
                comment("c1", "http://localhost:3000/cart", CommentState::Open),
                comment("c2", "http://localhost:3000/", CommentState::Open),
                comment("c3", "http://localhost:3000/cart#x", CommentState::Done),
                comment("c4", "http://localhost:3000/about", CommentState::Done),
            ],
        );
        let here: Vec<_> = m.on_page().map(|(n, c)| (n, c.id.as_str())).collect();
        assert_eq!(here, [(1, "c1"), (2, "c3")]);
        let other: Vec<_> = m.elsewhere().map(|c| c.id.as_str()).collect();
        assert_eq!(other, ["c2"], "done comments elsewhere stay out");
        assert_eq!(m.open_here(), 1);
    }

    #[test]
    fn missing_waits_for_the_page_to_say() {
        let mut m = PageComments::default();
        m.start(TabId::new());
        let c = comment("c1", "http://localhost:3000/", CommentState::Open);
        m.set_comments("http://localhost:3000/", vec![c.clone()]);
        assert!(!m.missing(&c));
        assert!(m.set_found(vec![]));
        assert!(m.missing(&c));
        assert!(!m.set_found(vec![]), "the same answer changes nothing");
        assert!(m.set_found(vec!["c1".into()]));
        assert!(!m.missing(&c));
        m.set_comments("http://localhost:3000/other", vec![c.clone()]);
        assert!(!m.missing(&c), "a new page forgets");
    }
}
