//! Page comments: the human points at an element and says what is wrong, and a coding
//! agent picks it up. See ADR 0058.
//!
//! The broker keeps the store and the rules on who may change what. Any agent may list
//! comments, open one, resolve one with a reply, and leave one of its own on a page in
//! its tab. Only the human edits or deletes, and reopens a done one. Opening a comment
//! puts the agent on its page: a tab it already has there, else the human's tab on
//! that page, taken as `take_tab` does, else a new tab. Private windows are never
//! listed, so their tabs are never taken. A comment an agent opened goes back to open
//! if the agent leaves without resolving it.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use tandem_comments::{Change, CommentStore, CommentsError};
use tandem_core::comment::{MAX_CONTEXT_BYTES, page_key};
use tandem_core::trail::Step;
use tandem_core::{
    Action, AgentId, Comment, CommentAuthor, CommentState, NewComment, NodeRef, ScreenshotOptions,
    SnapshotMode, SnapshotOptions, TabId,
};
use tandem_engine::EngineError;
use tokio::sync::broadcast;

use crate::{Broker, BrokerError, secrets};

/// How many new comments a slow listener may fall behind by.
const NEWS_BACKLOG: usize = 64;

/// What the broker keeps for comments.
pub(crate) struct Comments {
    store: Arc<CommentStore>,
    /// New comments the human wrote, for agents that want to hear of them.
    news: broadcast::Sender<Comment>,
    /// The comments each agent opened and has not resolved.
    taken: Mutex<HashMap<AgentId, HashSet<String>>>,
}

/// A comment the agent opened, and where.
#[derive(Debug, Clone)]
pub struct OpenedComment {
    /// The tab on the comment's page.
    pub tab: TabId,
    /// The element, when it was found on the page.
    pub node: Option<NodeRef>,
    /// The comment.
    pub comment: Comment,
}

fn refused(error: CommentsError) -> BrokerError {
    match error {
        CommentsError::Unknown(id) => BrokerError::Comment(format!("no comment {id}")),
        other => BrokerError::Comment(other.to_string()),
    }
}

/// Whether `comment` is on `site`: an origin, a host, a host and port, or a URL.
fn on_site(comment: &Comment, site: &str) -> bool {
    let site = site.trim().trim_end_matches('/').to_ascii_lowercase();
    if site.is_empty() {
        return true;
    }
    let origin = comment.site();
    if origin == site {
        return true;
    }
    if let Some(of) = tandem_core::site::of(&site) {
        return of == origin;
    }
    let host_port = origin.split_once("://").map_or(origin.as_str(), |(_, r)| r);
    let host = host_port.split(':').next().unwrap_or(host_port);
    site == host_port || site == host
}

impl Broker {
    /// Turns page comments on, kept in `store`. Off by default.
    #[must_use]
    pub fn with_comments(mut self, store: Arc<CommentStore>) -> Self {
        let (news, _) = broadcast::channel(NEWS_BACKLOG);
        let sender = news.clone();
        store.subscribe(Arc::new(move |change: &Change| {
            if let Change::Added(comment) = change
                && comment.by == CommentAuthor::Human
            {
                // No one listening is fine.
                let _ = sender.send(comment.clone());
            }
        }));
        self.comments = Some(Comments {
            store,
            news,
            taken: Mutex::default(),
        });
        self
    }

    /// The comment store, when comments are on.
    #[must_use]
    pub fn comment_store(&self) -> Option<&Arc<CommentStore>> {
        self.comments.as_ref().map(|c| &c.store)
    }

    /// New comments the human writes from now on. `None` when comments are off.
    #[must_use]
    pub fn comment_news(&self) -> Option<broadcast::Receiver<Comment>> {
        self.comments.as_ref().map(|c| c.news.subscribe())
    }

    fn comments_on(&self) -> Result<&Comments, BrokerError> {
        self.comments.as_ref().ok_or(BrokerError::CommentsOff)
    }

    /// The comments an agent asked for: open ones by default, on `site` if given,
    /// newest last.
    ///
    /// # Errors
    /// Comments are off, the agent is paused, or the store cannot be read.
    pub fn list_comments(
        &self,
        agent: AgentId,
        site: Option<&str>,
        all: bool,
    ) -> Result<Vec<Comment>, BrokerError> {
        let comments = self.comments_on()?;
        self.admit(agent)?;
        let list = comments.store.list().map_err(refused)?;
        Ok(list
            .into_iter()
            .filter(|c| all || c.state.is_open())
            .filter(|c| site.is_none_or(|s| on_site(c, s)))
            .collect())
    }

    /// Puts the agent on the comment's page, finds its element, and marks it taken.
    ///
    /// # Errors
    /// Comments are off, no such comment, the agent is paused, or the page could not
    /// be opened.
    pub async fn open_comment(
        &self,
        agent: AgentId,
        id: &str,
    ) -> Result<OpenedComment, BrokerError> {
        let comments = self.comments_on()?;
        self.admit(agent)?;
        let comment = comments.store.get(id).map_err(refused)?;
        let tab = self.tab_for_page(agent, &comment).await?;
        let node = {
            let mut page = self.agent_page(tab, secrets::Reads::Shown).await?;
            match page.find_target(&comment.target).await {
                Ok(node) => node,
                Err(EngineError::Unsupported { .. }) => None,
                Err(error) => {
                    tracing::debug!(%error, "could not look for a comment's element");
                    None
                }
            }
        };
        let name = self.agent_name(agent);
        let comment = comments.store.take(id, &name).map_err(refused)?;
        comments
            .taken
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(agent)
            .or_default()
            .insert(comment.id.clone());
        self.trail_read(
            tab,
            Step::OpenedComment {
                text: comment.text.clone(),
            },
            None,
        );
        tracing::info!(%agent, %tab, id, found = node.is_some(), "agent opened a comment");
        Ok(OpenedComment { tab, node, comment })
    }

    /// A tab of the agent's on the comment's page: one it holds there, else the
    /// human's tab there, taken, else a new one.
    async fn tab_for_page(&self, agent: AgentId, comment: &Comment) -> Result<TabId, BrokerError> {
        let on_page = |url: &str| page_key(url).is_some_and(|p| p == comment.page);
        let mine = {
            let state = self.state();
            state
                .tabs
                .iter()
                .find(|(_, t)| {
                    t.owner == agent && t.url.as_ref().is_some_and(|u| on_page(u.as_str()))
                })
                .map(|(id, _)| *id)
        };
        if let Some(tab) = mine {
            return Ok(tab);
        }
        let human = self
            .human_tabs()
            .await
            .into_iter()
            .filter(|t| on_page(&t.url))
            .max_by_key(|t| t.active)
            .map(|t| t.id);
        if let Some(tab) = human {
            self.take_tab(agent, tab).await?;
            return Ok(tab);
        }
        let url = url::Url::parse(&comment.url)
            .map_err(|_| BrokerError::Comment("the comment's page has no URL".to_owned()))?;
        let tab = self.open_tab(agent).await?;
        self.act(agent, tab, Action::Navigate { url }).await?;
        Ok(tab)
    }

    /// Marks a comment done, with a short reply the human reads.
    ///
    /// # Errors
    /// Comments are off, no such comment, an empty or long reply, or the agent is
    /// paused.
    pub fn resolve_comment(
        &self,
        agent: AgentId,
        id: &str,
        reply: &str,
    ) -> Result<Comment, BrokerError> {
        let comments = self.comments_on()?;
        self.admit(agent)?;
        let name = self.agent_name(agent);
        let comment = comments
            .store
            .resolve(id, Some((&name, reply)))
            .map_err(refused)?;
        comments
            .taken
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(agent)
            .or_default()
            .remove(id);
        if let Some(tab) = self.current_tab(agent) {
            self.trail_read(
                tab,
                Step::ResolvedComment {
                    text: comment.text.clone(),
                },
                None,
            );
        }
        tracing::info!(%agent, id, "agent resolved a comment");
        Ok(comment)
    }

    /// Leaves the agent's own comment on `node`, in its tab, for the human to read.
    ///
    /// # Errors
    /// Comments are off, authorization errors, bad text, or the engine could not
    /// describe the node.
    pub async fn add_comment(
        &self,
        agent: AgentId,
        tab: TabId,
        node: NodeRef,
        text: &str,
    ) -> Result<Comment, BrokerError> {
        let comments = self.comments_on()?;
        self.authorize(agent, tab)?;
        let url = self
            .state()
            .tabs
            .get(&tab)
            .and_then(|e| e.url.clone())
            .ok_or_else(|| BrokerError::Comment("open the page in the tab first".to_owned()))?;
        let (target, context, screenshot) = {
            let mut page = self.agent_page(tab, secrets::Reads::Shown).await?;
            let target = page.describe(&node).await?;
            let context = page
                .snapshot(SnapshotOptions {
                    mode: SnapshotMode::Interactive,
                    root: Some(node.clone()),
                    max_bytes: Some(MAX_CONTEXT_BYTES),
                    ..SnapshotOptions::default()
                })
                .await
                .map(|s| s.text)
                .unwrap_or_default();
            let screenshot = page
                .screenshot(ScreenshotOptions {
                    node_ref: Some(node.clone()),
                    full_page: false,
                })
                .await
                .ok()
                .map(|s| s.bytes);
            (target, context, screenshot)
        };
        let name = self.agent_name(agent);
        let comment = comments
            .store
            .add(NewComment {
                url: url.to_string(),
                title: String::new(),
                text: text.to_owned(),
                by: CommentAuthor::Agent { name },
                target,
                context,
                viewport: tandem_core::comment::Size::default(),
                screenshot,
            })
            .map_err(refused)?;
        self.trail_read(
            tab,
            Step::AddedComment {
                text: comment.text.clone(),
            },
            None,
        );
        tracing::info!(%agent, %tab, id = comment.id, "agent left a comment");
        Ok(comment)
    }

    /// The agent left. The comments it opened and did not resolve are open again.
    pub(crate) fn comments_released(&self, agent: AgentId) {
        let Some(comments) = &self.comments else {
            return;
        };
        let ids = comments
            .taken
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&agent)
            .unwrap_or_default();
        for id in ids {
            let still_taken = comments
                .store
                .get(&id)
                .is_ok_and(|c| matches!(c.state, CommentState::Taken { .. }));
            if still_taken && let Err(error) = comments.store.reopen(&id) {
                tracing::warn!(%error, "could not reopen a comment its agent left");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tandem_comments::CommentStore;
    use tandem_core::comment::{ElementTarget, Size};
    use tandem_core::{AgentId, CommentAuthor, CommentState, NewComment, NodeRef, TabId};

    use crate::test_engine::{Calls, Recorder};
    use crate::{Broker, BrokerError};

    fn human(url: &str, text: &str) -> NewComment {
        NewComment {
            url: url.into(),
            title: "Shop".into(),
            text: text.into(),
            by: CommentAuthor::Human,
            target: ElementTarget {
                role: "button".into(),
                name: "Pay".into(),
                css: "main > button".into(),
                tag: "button".into(),
                ..ElementTarget::default()
            },
            context: String::new(),
            viewport: Size::default(),
            screenshot: None,
        }
    }

    fn broker() -> (Broker, Recorder, Calls, Arc<CommentStore>) {
        let engine = Recorder::default();
        let calls = engine.calls();
        let store = Arc::new(CommentStore::in_memory());
        let broker = Broker::new()
            .with_backend(Arc::new(engine.clone()))
            .with_comments(Arc::clone(&store));
        (broker, engine, calls, store)
    }

    fn calls(calls: &Calls) -> Vec<String> {
        calls.lock().unwrap().clone()
    }

    #[tokio::test]
    async fn comments_are_refused_while_off() {
        let b = Broker::new();
        assert!(matches!(
            b.list_comments(AgentId::new(), None, false),
            Err(BrokerError::CommentsOff)
        ));
    }

    #[tokio::test]
    async fn an_agent_lists_open_comments_by_site() {
        let (b, _, _, store) = broker();
        store.add(human("http://localhost:3000/cart", "a")).unwrap();
        let done = store.add(human("http://localhost:3000/", "b")).unwrap();
        store.resolve(&done.id, None).unwrap();
        store.add(human("https://shop.example/", "c")).unwrap();
        let agent = AgentId::new();
        let texts =
            |v: Vec<tandem_core::Comment>| v.into_iter().map(|c| c.text).collect::<Vec<_>>();
        assert_eq!(
            texts(b.list_comments(agent, None, false).unwrap()),
            ["a", "c"]
        );
        assert_eq!(
            texts(
                b.list_comments(agent, Some("localhost:3000"), true)
                    .unwrap()
            ),
            ["a", "b"]
        );
        assert_eq!(
            texts(
                b.list_comments(agent, Some("http://localhost:3000/x"), false)
                    .unwrap()
            ),
            ["a"]
        );
        assert_eq!(
            texts(b.list_comments(agent, Some("shop.example"), false).unwrap()),
            ["c"]
        );
    }

    #[tokio::test]
    async fn opening_a_comment_takes_the_humans_tab_on_its_page() {
        let (b, engine, calls_, store) = broker();
        let c = store
            .add(human("http://localhost:3000/cart?x", "wrong total"))
            .unwrap();
        let tab = TabId::new();
        engine.set_human_tab_urls(&[
            (TabId::new(), "http://localhost:3000/"),
            (tab, "http://localhost:3000/cart"),
        ]);
        let agent = AgentId::new();
        b.set_agent_name(agent, "claude");
        let opened = b.open_comment(agent, &c.id).await.unwrap();
        assert_eq!(opened.tab, tab);
        assert_eq!(opened.node, Some(NodeRef::from("e1")));
        assert_eq!(
            opened.comment.state,
            CommentState::Taken {
                agent: "claude".into()
            }
        );
        let seen = calls(&calls_);
        assert!(seen.iter().any(|c| c.starts_with("take ")), "{seen:?}");
        assert!(seen.contains(&"find main > button".to_owned()), "{seen:?}");
    }

    #[tokio::test]
    async fn opening_a_comment_with_no_tab_opens_one() {
        let (b, _, calls_, store) = broker();
        let c = store.add(human("http://localhost:3000/cart", "x")).unwrap();
        let agent = AgentId::new();
        let opened = b.open_comment(agent, &c.id).await.unwrap();
        let seen = calls(&calls_);
        assert!(seen.iter().any(|c| c.starts_with("open ")), "{seen:?}");
        assert!(
            seen.contains(&"navigate http://localhost:3000/cart".to_owned()),
            "{seen:?}"
        );
        // A second open reuses the tab the agent is on.
        let again = b.open_comment(agent, &c.id).await.unwrap();
        assert_eq!(again.tab, opened.tab);
        assert_eq!(
            calls(&calls_)
                .iter()
                .filter(|c| c.starts_with("open "))
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn resolving_leaves_a_reply_and_leaving_reopens_the_rest() {
        let (b, _, _, store) = broker();
        let a = store.add(human("http://localhost:3000/", "a")).unwrap();
        let c = store.add(human("http://localhost:3000/", "c")).unwrap();
        let agent = AgentId::new();
        b.set_agent_name(agent, "claude");
        b.open_comment(agent, &a.id).await.unwrap();
        b.open_comment(agent, &c.id).await.unwrap();
        let done = b.resolve_comment(agent, &a.id, "Fixed the sum").unwrap();
        assert_eq!(done.state, CommentState::Done);
        assert_eq!(done.reply.unwrap().agent, "claude");
        assert!(matches!(
            b.resolve_comment(agent, &a.id, "   "),
            Err(BrokerError::Comment(_))
        ));
        b.agent_gone(agent);
        assert_eq!(store.get(&a.id).unwrap().state, CommentState::Done);
        assert_eq!(store.get(&c.id).unwrap().state, CommentState::Open);
    }

    #[tokio::test]
    async fn an_agent_can_leave_its_own_comment() {
        let (b, _, calls_, store) = broker();
        let agent = AgentId::new();
        b.set_agent_name(agent, "claude");
        let tab = b.open_tab(agent).await.unwrap();
        b.act(
            agent,
            tab,
            tandem_core::Action::Navigate {
                url: url::Url::parse("http://localhost:3000/cart").unwrap(),
            },
        )
        .await
        .unwrap();
        let c = b
            .add_comment(agent, tab, NodeRef::from("e7"), "Can't reproduce at 320px")
            .await
            .unwrap();
        assert_eq!(
            c.by,
            CommentAuthor::Agent {
                name: "claude".into()
            }
        );
        assert_eq!(c.target.css, "#e7");
        assert_eq!(store.list().unwrap().len(), 1);
        let seen = calls(&calls_);
        assert!(seen.contains(&"describe e7".to_owned()), "{seen:?}");
    }

    #[tokio::test]
    async fn only_the_humans_new_comments_are_news() {
        let (b, _, _, store) = broker();
        let mut news = b.comment_news().unwrap();
        store.add(human("http://localhost:3000/", "mine")).unwrap();
        let mut theirs = human("http://localhost:3000/", "theirs");
        theirs.by = CommentAuthor::Agent {
            name: "claude".into(),
        };
        store.add(theirs).unwrap();
        assert_eq!(news.try_recv().unwrap().text, "mine");
        assert!(news.try_recv().is_err());
    }
}
