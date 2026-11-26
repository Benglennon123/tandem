//! The link between the chrome and the history store.
//!
//! [`HistoryLink`] records a visit each time a tab's page commits a new URL, and
//! fills in the title when it arrives.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::SystemTime;

use tandem_core::{Control, TabId};
use tandem_history::{HistoryStore, Visitor};

use super::browser::{Browser, Tab};

/// Records the visible tabs' navigations in history.
#[derive(Debug)]
pub struct HistoryLink {
    store: Arc<HistoryStore>,
    /// The last URL recorded for each tab, so one commit counts once.
    recorded: HashMap<TabId, String>,
}

impl HistoryLink {
    /// Links a store.
    #[must_use]
    pub fn new(store: Arc<HistoryStore>) -> Self {
        Self {
            store,
            recorded: HashMap::new(),
        }
    }

    /// The store.
    #[must_use]
    pub fn store(&self) -> &Arc<HistoryStore> {
        &self.store
    }

    /// Records a visit when a tab's page commits a new URL.
    pub fn url_committed(&mut self, browser: &Browser, tab: TabId) {
        self.recorded.retain(|id, _| browser.tab(*id).is_some());
        let Some(t) = browser.tab(tab) else { return };
        if !is_recordable(&t.url) || self.recorded.get(&tab) == Some(&t.url) {
            return;
        }
        // The title still belongs to the previous page. The new one arrives later.
        match self
            .store
            .record_visit(&t.url, "", &visitor(t), SystemTime::now())
        {
            Ok(()) => {
                self.recorded.insert(tab, t.url.clone());
            }
            Err(error) => tracing::warn!(%error, %tab, "could not record a visit"),
        }
    }

    /// Stores the title a tab's page reported against the visit recorded for it.
    pub fn title_changed(&mut self, browser: &Browser, tab: TabId) {
        let Some(t) = browser.tab(tab) else { return };
        if self.recorded.get(&tab) != Some(&t.url) {
            return;
        }
        if let Err(error) = self.store.set_title(&t.url, &t.title) {
            tracing::warn!(%error, %tab, "could not save a page title");
        }
    }
}

/// Who is driving a tab: its agent while the agent has control, otherwise the human.
#[must_use]
pub fn visitor(tab: &Tab) -> Visitor {
    match &tab.agent {
        Some(agent) if agent.control == Control::Agent => Visitor::Agent(agent.name.clone()),
        _ => Visitor::Human,
    }
}

/// True for URLs worth keeping in history: web pages and local files.
#[must_use]
pub fn is_recordable(url: &str) -> bool {
    ["http://", "https://", "file://"]
        .iter()
        .any(|scheme| url.starts_with(scheme))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::browser::AgentTab;

    fn link() -> anyhow::Result<HistoryLink> {
        Ok(HistoryLink::new(Arc::new(HistoryStore::in_memory()?)))
    }

    #[test]
    fn a_commit_records_one_visit_and_its_title() -> anyhow::Result<()> {
        let mut link = link()?;
        let mut b = Browser::default();
        let tab = b.open_tab("https://a.test/", "");
        link.url_committed(&b, tab);
        // The same URL reported again, as a redirect echo would, is not a second visit.
        link.url_committed(&b, tab);
        b.set_title(tab, "A page")?;
        link.title_changed(&b, tab);
        let e = link.store().get("https://a.test/")?;
        assert_eq!(
            e.map(|e| (e.human_visits, e.title)),
            Some((1, "A page".into()))
        );
        Ok(())
    }

    #[test]
    fn a_title_for_an_unrecorded_page_is_ignored() -> anyhow::Result<()> {
        let mut link = link()?;
        let mut b = Browser::default();
        let tab = b.open_tab("https://a.test/", "");
        link.url_committed(&b, tab);
        b.set_url(tab, "about:blank")?;
        b.set_title(tab, "Blank")?;
        link.title_changed(&b, tab);
        let e = link.store().get("https://a.test/")?;
        assert_eq!(e.map(|e| e.title), Some(String::new()));
        Ok(())
    }

    #[test]
    fn internal_pages_are_not_recorded() -> anyhow::Result<()> {
        let mut link = link()?;
        let mut b = Browser::default();
        let tab = b.open_tab("about:blank", "");
        link.url_committed(&b, tab);
        b.set_url(tab, "data:text/html,hi")?;
        link.url_committed(&b, tab);
        assert!(link.store().recent("", 10)?.is_empty());
        Ok(())
    }

    #[test]
    fn agent_visits_are_marked_until_the_human_takes_over() -> anyhow::Result<()> {
        let mut link = link()?;
        let mut b = Browser::default();
        let tab = b.open_agent_tab("Claude", "https://a.test/", "");
        link.url_committed(&b, tab);
        assert_eq!(
            link.store().get("https://a.test/")?.map(|e| e.last_visitor),
            Some(Visitor::Agent("Claude".into()))
        );
        b.set_control(tab, Control::Human)?;
        b.set_url(tab, "https://b.test/")?;
        link.url_committed(&b, tab);
        assert_eq!(
            link.store().get("https://b.test/")?.map(|e| e.last_visitor),
            Some(Visitor::Human)
        );
        Ok(())
    }

    #[test]
    fn visitor_reads_the_tab() {
        let mut tab = Tab::new("https://a.test/", "");
        assert_eq!(visitor(&tab), Visitor::Human);
        tab.agent = Some(AgentTab {
            name: "Codex".into(),
            control: Control::Agent,
        });
        assert_eq!(visitor(&tab), Visitor::Agent("Codex".into()));
        tab.agent = Some(AgentTab {
            name: "Codex".into(),
            control: Control::AwaitingHuman {
                reason: "captcha".into(),
            },
        });
        assert_eq!(visitor(&tab), Visitor::Human);
    }
}
