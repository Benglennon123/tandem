//! What pages report on their own: popups they open, closing, and downloads.
//!
//! A page another page opens, such as a `window.open` popup, becomes a tab of the
//! same agent, with `opener` set. The opener's next action result names it in
//! `new_tabs`. A page that closes, by script or because the human closed it, leaves
//! the broker. See [`PageReport`].

use std::sync::{Mutex, Weak};

use tandem_core::{AgentId, LogEntry, TabId};
use tandem_engine::{AttentionHook, NewPage, PageOwner, PageReport, ReportHook};
use tokio::sync::Mutex as AsyncMutex;
use url::Url;

use crate::tab::TabEntry;
use crate::{Arc, Broker, BrokerError, State, lock_state, page_prompts};

impl Broker {
    /// The owner handed to a tab's page: the agent's name, and hooks for prompts,
    /// popups, closing and downloads.
    pub(crate) fn page_owner(&self, agent: AgentId, tab: TabId) -> PageOwner {
        owner_for(&self.state, self.agent_name(agent), tab)
    }

    /// Closes one of the agent's tabs, because it asked to. This is the only way an
    /// agent's tab closes on the agent's side. Letting go of it, as when the agent
    /// disconnects, leaves it open for the human. See ADR 0040.
    ///
    /// # Errors
    /// [`BrokerError::UnknownTab`], [`BrokerError::NotOwner`], [`BrokerError::Paused`],
    /// [`BrokerError::HumansTab`] for a tab taken from the human, or an engine error
    /// if the engine cannot close it.
    pub fn close_tab(&self, agent: AgentId, tab: TabId) -> Result<(), BrokerError> {
        self.authorize(agent, tab)?;
        if self.state().tabs.get(&tab).is_some_and(|t| t.taken) {
            return Err(BrokerError::HumansTab(tab));
        }
        let backend = self.backend.as_ref().ok_or(BrokerError::NoBackend)?;
        // Close first. Dropping the page after only lets go of a tab already closing.
        backend.close_page(tab)?;
        self.record(agent, tab, LogEntry::CloseTab)?;
        let page = remove(&self.state, tab);
        tracing::info!(%agent, %tab, "tab closed by agent");
        drop(page);
        Ok(())
    }
}

/// The owner for the page of `tab`. Its hooks hold the broker's state weakly, so a
/// page that outlives the broker reports to nobody.
fn owner_for(state: &Arc<Mutex<State>>, name: String, tab: TabId) -> PageOwner {
    let weak = Arc::downgrade(state);
    let hold = lock_state(state)
        .tabs
        .get(&tab)
        .map(|t| t.hold.clone())
        .unwrap_or_default();
    let attention: AttentionHook = Arc::new({
        let weak = weak.clone();
        move |attention| {
            if let Some(state) = weak.upgrade() {
                page_prompts::page_attention(&state, tab, attention);
            }
        }
    });
    let report: ReportHook = Arc::new({
        let name = name.clone();
        move |report| on_report(&weak, &name, tab, report)
    });
    PageOwner {
        agent: name,
        attention,
        report,
        hold,
    }
}

fn on_report(weak: &Weak<Mutex<State>>, name: &str, tab: TabId, report: PageReport) {
    let Some(state) = weak.upgrade() else {
        return;
    };
    match report {
        PageReport::Opened { url, page } => opened(&state, name, tab, url, page),
        PageReport::Closed => {
            if remove(&state, tab).is_some() {
                tracing::info!(%tab, "tab closed by its page or the human");
            }
        }
        PageReport::Download(news) => crate::downloads::news(&state, tab, news),
    }
}

/// Registers the page `opener` opened as a tab of the same agent.
fn opened(state: &Arc<Mutex<State>>, name: &str, opener: TabId, url: Option<Url>, page: NewPage) {
    let tab = TabId::new();
    {
        let mut s = lock_state(state);
        let Some(parent) = s.tabs.get_mut(&opener) else {
            // The opener is gone. Dropping `page` closes the new page.
            return;
        };
        parent.new_tabs.push(tab);
        let opener_private = parent.hold.is_private();
        let mut entry = TabEntry::new(parent.owner);
        entry.opener = Some(opener);
        // Opened while the human had the opener, so it may hold what they entered.
        if opener_private {
            entry.hold.human_took();
            entry.hold.human_left();
            entry.scrub = 1;
        }
        entry.url = url;
        tracing::info!(%opener, %tab, owner = %entry.owner, "page opened a tab");
        // Register the tab first, so a prompt the page raises at once finds it.
        s.tabs.insert(tab, entry);
    }
    let page = page(owner_for(state, name.to_owned(), tab));
    crate::agents::hold(&mut lock_state(state), tab, Arc::new(AsyncMutex::new(page)));
}

/// Takes a tab out of the broker and hands back its page, for the caller to drop
/// outside the lock.
fn remove(state: &Mutex<State>, tab: TabId) -> Option<crate::PageHandle> {
    crate::agents::forget(&mut lock_state(state), tab)
}

#[cfg(test)]
mod tests {
    use tandem_core::Action;

    use super::*;
    use crate::test_engine::Recorder;

    fn broker() -> (Broker, Recorder) {
        let recorder = Recorder::default();
        let broker = Broker::new().with_backend(Arc::new(recorder.clone()));
        (broker, recorder)
    }

    #[tokio::test]
    async fn a_popup_becomes_a_tab_of_the_same_agent() {
        let (b, recorder) = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        let url = Url::parse("http://127.0.0.1/ui/oauth.html").unwrap();
        recorder.open_popup(0, Some(url.clone()));

        let tabs = b.tabs(agent);
        assert_eq!(tabs.len(), 2);
        let popup = tabs.iter().find(|t| t.opener == Some(tab)).unwrap();
        assert_eq!(popup.url, Some(url));

        // The opener's next result names it once.
        let result = b.act(agent, tab, Action::Reload).await.unwrap();
        assert_eq!(result.new_tabs, [popup.id]);
        let result = b.act(agent, tab, Action::Reload).await.unwrap();
        assert!(result.new_tabs.is_empty());

        // The popup is the agent's to drive, and only the agent's.
        b.act(agent, popup.id, Action::Back).await.unwrap();
        let other = AgentId::new();
        assert!(matches!(
            b.act(other, popup.id, Action::Back).await,
            Err(BrokerError::NotOwner { .. })
        ));
    }

    #[tokio::test]
    async fn a_popup_from_the_humans_time_is_cleared_before_it_is_read() {
        let (b, recorder) = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.human_takeover(tab).unwrap();
        recorder.open_popup(0, None);
        assert!(recorder.owner(1).hold.is_private());
        b.hand_back(tab).unwrap();
        let tabs = b.tabs(agent);
        let popup = tabs.iter().find(|t| t.opener == Some(tab)).unwrap().id;
        b.act(agent, popup, Action::Reload).await.unwrap();
        let calls = recorder.calls().lock().unwrap().clone();
        assert!(calls.contains(&"clear_secrets".to_owned()), "{calls:?}");
        assert!(!recorder.owner(1).hold.is_private());
    }

    #[tokio::test]
    async fn a_page_that_closes_leaves_the_broker() {
        let (b, recorder) = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        recorder.close_page(0);
        assert!(b.tabs(agent).is_empty());
        assert!(matches!(
            b.act(agent, tab, Action::Reload).await,
            Err(BrokerError::UnknownTab(_))
        ));
    }

    #[tokio::test]
    async fn close_tab_takes_only_the_agents_own_tab() {
        let (b, recorder) = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        assert!(matches!(
            b.close_tab(AgentId::new(), tab),
            Err(BrokerError::NotOwner { .. })
        ));
        b.human_takeover(tab).unwrap();
        assert!(matches!(
            b.close_tab(agent, tab),
            Err(BrokerError::Paused { .. })
        ));
        b.hand_back(tab).unwrap();
        b.close_tab(agent, tab).unwrap();
        assert!(b.tabs(agent).is_empty());
        let calls = recorder.calls().lock().unwrap().clone();
        assert_eq!(calls[calls.len() - 2..], ["close", "drop"]);
        assert!(matches!(
            b.close_tab(agent, tab),
            Err(BrokerError::UnknownTab(_))
        ));
    }
}
