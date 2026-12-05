//! Page comments in the chrome, as plain data. See ADR 0058.
//!
//! One tab per window can be in comment mode. While it is:
//!
//! - a small pill at the top of the page says so, with how many comments are open,
//! - the page highlights what is under the pointer, and pins mark the comments,
//! - a click on an element opens one card beside it: a new comment, or the comment
//!   the element already has, with the agent's reply,
//! - the pill's count drops a list of the site's comments, one line each.
//!
//! Escape steps back one at a time: the card, then the list, then the mode. The
//! AppKit layer is `mac::controller::comments`. The engine draws the pins.
//!
//! - [`card`]: what the card says about a comment, and its menu.
//! - [`rows`]: the list's rows.
//! - [`pill`]: the mode pill's words.
//! - [`pins`]: the pins on the page, numbered as the list is.
//! - [`handoff`]: the ready prompt and the Claude Code link a comment hands off with.
//! - [`place`]: where the pill, the list and the card sit over the page.

pub mod card;
pub mod handoff;
pub mod pill;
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

/// Where an element is, for placing the card beside it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Anchor {
    /// The element's box in the viewport, in CSS pixels.
    pub view: Rect,
    /// The viewport, in CSS pixels.
    pub viewport: Size,
}

/// An element the human picked that has no comment yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    /// The element, such as `button "Pay now"`.
    pub label: String,
    /// Where it is.
    pub at: Anchor,
}

/// What the card shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Card {
    /// A new comment on an element.
    New(Draft),
    /// A comment the page already has.
    Comment {
        /// Its ID.
        id: String,
        /// Where its element is.
        at: Anchor,
    },
}

impl Card {
    /// Where its element is.
    #[must_use]
    pub fn at(&self) -> Anchor {
        match self {
            Self::New(d) => d.at,
            Self::Comment { at, .. } => *at,
        }
    }
}

/// What the human can do to a comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommentAction {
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

/// What Escape does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Back {
    /// Closes the card.
    Card,
    /// Closes the list.
    List,
    /// Leaves comment mode.
    Leave,
}

/// Comment mode in one window.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PageComments {
    /// The tab in comment mode.
    on: Option<TabId>,
    /// The card, while one shows.
    card: Option<Card>,
    /// Whether the list is down.
    list: bool,
    /// The page the tab is on, as [`page_key`] gives it.
    page: String,
    /// The comments on the tab's site, oldest first.
    comments: Vec<Comment>,
    /// The comments whose element the page found, once it said.
    found: Option<HashSet<String>>,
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

    /// The card, while one shows.
    #[must_use]
    pub fn card(&self) -> Option<&Card> {
        self.card.as_ref()
    }

    /// The human picked an element with no comment in `tab`. Ignored if the tab left
    /// comment mode. The list goes up, so the card has the page.
    pub fn picked(&mut self, tab: TabId, draft: Draft) -> bool {
        self.open(tab, Card::New(draft))
    }

    /// A comment's element is in view in `tab`: show its card.
    pub fn showing(&mut self, tab: TabId, id: String, at: Anchor) -> bool {
        self.open(tab, Card::Comment { id, at })
    }

    fn open(&mut self, tab: TabId, card: Card) -> bool {
        if self.on != Some(tab) {
            return false;
        }
        self.card = Some(card);
        self.list = false;
        true
    }

    /// Closes the card. Returns it.
    pub fn close_card(&mut self) -> Option<Card> {
        self.card.take()
    }

    /// Whether the list is down.
    #[must_use]
    pub fn list_open(&self) -> bool {
        self.list
    }

    /// Drops the list, or puts it up. The card closes while the list is down.
    pub fn toggle_list(&mut self) {
        self.list = !self.list;
        if self.list {
            self.card = None;
        }
    }

    /// What Escape does now: the card, then the list, then the mode.
    #[must_use]
    pub fn back(&self) -> Back {
        if self.card.is_some() {
            Back::Card
        } else if self.list {
            Back::List
        } else {
            Back::Leave
        }
    }

    /// Puts the list up.
    pub fn close_list(&mut self) {
        self.list = false;
    }

    /// The tab's page and its site's comments. A new page forgets what was found and
    /// closes the card. A comment that went away takes its card with it.
    pub fn set_comments(&mut self, url: &str, comments: Vec<Comment>) {
        let page = page_key(url).unwrap_or_default();
        if page != self.page {
            self.found = None;
            self.card = None;
        }
        if let Some(Card::Comment { id, .. }) = &self.card
            && !comments.iter().any(|c| &c.id == id)
        {
            self.card = None;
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

    /// A comment's number on this page, or `None` for one elsewhere.
    #[must_use]
    pub fn number(&self, id: &str) -> Option<usize> {
        self.on_page().find(|(_, c)| c.id == id).map(|(n, _)| n)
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
            && comment.page == self.page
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

    /// How many comments elsewhere on the site are open.
    #[must_use]
    pub fn open_elsewhere(&self) -> usize {
        self.elsewhere().count()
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

    pub(crate) fn draft() -> Draft {
        Draft {
            label: "button \"Pay\"".into(),
            at: Anchor::default(),
        }
    }

    #[test]
    fn one_tab_at_a_time_is_in_comment_mode() {
        let (a, b) = (TabId::new(), TabId::new());
        let mut m = PageComments::default();
        assert_eq!(m.start(a), None);
        assert!(m.is_on(a));
        assert!(m.picked(a, draft()));
        assert_eq!(m.start(a), None, "starting again keeps the card");
        assert!(m.card().is_some());
        assert_eq!(m.start(b), Some(a));
        assert!(m.card().is_none());
        assert!(!m.picked(a, draft()), "a pick from the old tab is dropped");
        assert_eq!(m.stop(), Some(b));
        assert_eq!(m.tab(), None);
    }

    #[test]
    fn escape_steps_back_one_at_a_time() {
        let tab = TabId::new();
        let mut m = PageComments::default();
        m.start(tab);
        assert_eq!(m.back(), Back::Leave);
        m.toggle_list();
        assert_eq!(m.back(), Back::List);
        m.picked(tab, draft());
        assert!(!m.list_open(), "a card puts the list up");
        assert_eq!(m.back(), Back::Card);
        m.toggle_list();
        assert!(m.card().is_none(), "the list closes the card");
    }

    #[test]
    fn a_click_on_a_commented_element_opens_its_comment() {
        let tab = TabId::new();
        let mut m = PageComments::default();
        m.start(tab);
        m.set_comments(
            "https://a.test/",
            vec![comment("c1", "https://a.test/", CommentState::Open)],
        );
        assert!(m.showing(tab, "c1".into(), Anchor::default()));
        assert!(matches!(m.card(), Some(Card::Comment { id, .. }) if id == "c1"));
        m.set_comments("https://a.test/", vec![]);
        assert!(m.card().is_none(), "a deleted comment takes its card");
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
        assert_eq!((m.open_here(), m.open_elsewhere()), (1, 1));
        assert_eq!(m.number("c3"), Some(2));
        assert_eq!(m.number("c2"), None);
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
