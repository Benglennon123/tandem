//! The human's tabs an agent takes, and gives back.
//!
//! A taken tab keeps its place in the sidebar and in the saved session. While the
//! agent holds it, it shows the agent like any agent tab, and the human's click takes
//! it over. Letting go removes the agent and leaves the tab open, never closed.
//!
//! A tab an agent opened and left can be taken too, until the human uses it. It stays
//! in the agent group with its trail, and is done again when the agent lets go.

use tandem_core::{Control, HumanTab, TabId};

use super::{AgentTab, Browser};
use crate::UiMacError;
use crate::model::trail::Entry;

impl Browser {
    /// The tabs no agent holds, for an agent to choose from. `active` marks the one
    /// the human is looking at.
    #[must_use]
    pub fn human_tabs(&self) -> Vec<HumanTab> {
        let active = self.active_tab().map(|t| t.id);
        let mut tabs: Vec<HumanTab> = self
            .tabs()
            .filter(|t| t.agent.as_ref().is_none_or(AgentTab::left))
            .map(|t| HumanTab {
                id: t.id,
                url: t.url.clone(),
                title: t.title.clone(),
                active: Some(t.id) == active,
                left: t.agent.is_some(),
            })
            .collect();
        tabs.sort_by_key(|t| (!t.active, t.id));
        tabs
    }

    /// Hands one of the human's tabs to `agent`, which drives it from now on.
    ///
    /// # Errors
    /// [`UiMacError::UnknownTab`], or [`UiMacError::AgentHasTab`] if an agent holds it.
    pub fn take_for_agent(&mut self, tab: TabId, agent: &str) -> Result<(), UiMacError> {
        let t = self.tab_mut(tab)?;
        if let Some(left) = t.agent.as_mut().filter(|a| a.left()) {
            agent.clone_into(&mut left.name);
            left.done = false;
            left.control = Control::Agent;
            left.trail.push(Entry::Took);
            tracing::debug!(%tab, "agent took up a tab an agent left");
            return Ok(());
        }
        if t.agent.is_some() {
            return Err(UiMacError::AgentHasTab(tab));
        }
        let mut agent = AgentTab::new(agent, true);
        agent.trail.push(Entry::Took);
        t.agent = Some(agent);
        tracing::debug!(%tab, "agent took a human tab");
        Ok(())
    }

    /// The agent let go of a tab it took. It is the human's again. Returns false, and
    /// changes nothing, for a tab no agent took.
    pub fn give_back(&mut self, tab: TabId) -> bool {
        let Ok(t) = self.tab_mut(tab) else {
            return false;
        };
        if !t.agent.as_ref().is_some_and(|a| a.taken) {
            return false;
        }
        t.agent = None;
        tracing::debug!(%tab, "taken tab given back");
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PageInput, SavedSession, Section};

    fn browser() -> (Browser, TabId, TabId) {
        let mut b = Browser::new("Personal");
        let first = b.open_tab("https://mail.test/", "Mail");
        let second = b.open_tab("https://docs.test/", "Docs");
        (b, first, second)
    }

    #[test]
    fn human_tabs_put_the_shown_tab_first_and_skip_agent_tabs() {
        let (mut b, first, second) = browser();
        b.open_agent_tab("claude", "https://agent.test/", "");
        let tabs = b.human_tabs();
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].id, second);
        assert!(tabs[0].active);
        assert_eq!(tabs[1].id, first);
        assert_eq!(tabs[1].title, "Mail");
    }

    #[test]
    fn a_taken_tab_stays_in_place_and_is_saved() {
        let (mut b, first, _) = browser();
        b.take_for_agent(first, "claude").unwrap();
        let space = &b.spaces()[0];
        assert!(space.section(Section::Tabs).contains(&first));
        assert!(space.section(Section::Agents).is_empty());
        assert!(!b.tab(first).unwrap().in_agent_group());

        let (saved, _) = SavedSession::restore_or_first_run(
            Some(&SavedSession::capture(&b, &Default::default())),
            "Personal",
        );
        assert!(saved.tabs().any(|t| t.url == "https://mail.test/"));
    }

    #[test]
    fn the_human_can_take_over_a_taken_tab() {
        let (mut b, first, _) = browser();
        b.take_for_agent(first, "claude").unwrap();
        assert_eq!(
            b.human_input(first, PageInput::MouseDown),
            Some(Control::Human)
        );
    }

    #[test]
    fn giving_back_leaves_the_tab_open_and_the_humans() {
        let (mut b, first, _) = browser();
        b.take_for_agent(first, "claude").unwrap();
        assert!(b.give_back(first));
        let tab = b.tab(first).unwrap();
        assert!(tab.agent.is_none());
        assert_eq!(tab.url, "https://mail.test/");
        assert!(!b.give_back(first));
    }

    #[test]
    fn an_agent_tab_cannot_be_taken_or_given_back() {
        let (mut b, first, _) = browser();
        let agents = b.open_agent_tab("claude", "https://agent.test/", "");
        assert!(matches!(
            b.take_for_agent(agents, "codex"),
            Err(UiMacError::AgentHasTab(_))
        ));
        b.take_for_agent(first, "claude").unwrap();
        assert!(matches!(
            b.take_for_agent(first, "codex"),
            Err(UiMacError::AgentHasTab(_))
        ));
        assert!(!b.give_back(agents));
        assert!(b.tab(agents).is_some_and(|t| t.agent.is_some()));
    }
}
