//! The link between the chrome and the history store.
//!
//! [`HistoryLink`] records a visit each time a tab's page commits a new URL, and
//! fills in the title when it arrives. Writes go through a [`HistoryWriter`], so the
//! main thread never waits on SQLite.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::SystemTime;

use tandem_core::{Control, TabId};
use tandem_history::{HistoryStore, HistoryWriter, Visitor};

use super::browser::{Browser, Tab};

/// Records the visible tabs' navigations in history.
#[derive(Debug)]
pub struct HistoryLink {
    writer: Arc<HistoryWriter>,
    /// The last URL recorded for each tab, so one commit counts once.
    recorded: HashMap<TabId, String>,
}

impl HistoryLink {
    /// Links a writer. Every window may share one.
    #[must_use]
    pub fn new(writer: Arc<HistoryWriter>) -> Self {
        Self {
            writer,
            recorded: HashMap::new(),
        }
    }

    /// The store, for reads.
    #[must_use]
    pub fn store(&self) -> &Arc<HistoryStore> {
        self.writer.store()
    }

    /// The writer, for writes that must stay in order with visits.
    #[must_use]
    pub fn writer(&self) -> &HistoryWriter {
        &self.writer
    }

    /// Records a visit when a tab's page commits a new URL. Returns the URL when
    /// it recorded a visit by the human.
    pub fn url_committed(&mut self, browser: &Browser, tab: TabId) -> Option<String> {
        self.recorded.retain(|id, _| browser.tab(*id).is_some());
        let t = browser.tab(tab)?;
        if !is_recordable(&t.url) || self.recorded.get(&tab) == Some(&t.url) {
            return None;
        }
        // The title still belongs to the previous page. The new one arrives later.
        let who = visitor(t);
        self.writer
            .record_visit(&t.url, "", &who, SystemTime::now());
        self.recorded.insert(tab, t.url.clone());
        (!who.is_agent()).then(|| t.url.clone())
    }

    /// Stores the title a tab's page reported against the visit recorded for it.
    pub fn title_changed(&mut self, browser: &Browser, tab: TabId) {
        let Some(t) = browser.tab(tab) else { return };
        if self.recorded.get(&tab) != Some(&t.url) {
            return;
        }
        self.writer.set_title(&t.url, &t.title);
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

    impl HistoryLink {
        /// The store, once every queued write has landed.
        fn flushed(&self) -> &Arc<HistoryStore> {
            self.writer.flush();
            self.store()
        }
    }

    fn link() -> anyhow::Result<HistoryLink> {
        let store = Arc::new(HistoryStore::in_memory()?);
        Ok(HistoryLink::new(Arc::new(HistoryWriter::start(store)?)))
    }

    #[test]
    fn a_commit_records_one_visit_and_its_title() -> anyhow::Result<()> {
        let mut link = link()?;
        let mut b = Browser::default();
        let tab = b.open_tab("https://a.test/", "");
        assert_eq!(
            link.url_committed(&b, tab).as_deref(),
            Some("https://a.test/")
        );
        // The same URL reported again, as a redirect echo would, is not a second visit.
        assert_eq!(link.url_committed(&b, tab), None);
        b.set_title(tab, "A page")?;
        link.title_changed(&b, tab);
        let e = link.flushed().get("https://a.test/")?;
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
        let e = link.flushed().get("https://a.test/")?;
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
        assert!(link.flushed().recent("", 10)?.is_empty());
        Ok(())
    }

    #[test]
    fn agent_visits_are_marked_until_the_human_takes_over() -> anyhow::Result<()> {
        let mut link = link()?;
        let mut b = Browser::default();
        let tab = b.open_agent_tab("Claude", "https://a.test/", "");
        link.url_committed(&b, tab);
        assert_eq!(
            link.flushed()
                .get("https://a.test/")?
                .map(|e| e.last_visitor),
            Some(Visitor::Agent("Claude".into()))
        );
        b.set_control(tab, Control::Human)?;
        b.set_url(tab, "https://b.test/")?;
        link.url_committed(&b, tab);
        assert_eq!(
            link.flushed()
                .get("https://b.test/")?
                .map(|e| e.last_visitor),
            Some(Visitor::Human)
        );
        Ok(())
    }

    #[test]
    fn visitor_reads_the_tab() {
        let mut tab = Tab::new("https://a.test/", "");
        assert_eq!(visitor(&tab), Visitor::Human);
        tab.agent = Some(AgentTab::new("Codex", false));
        assert_eq!(visitor(&tab), Visitor::Agent("Codex".into()));
        tab.agent = Some(AgentTab {
            control: Control::AwaitingHuman {
                reason: "captcha".into(),
            },
            ..AgentTab::new("Codex", false)
        });
        assert_eq!(visitor(&tab), Visitor::Human);
    }
}
