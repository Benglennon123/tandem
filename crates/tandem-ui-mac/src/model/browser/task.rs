//! What an agent says it is doing, shown at the top of its tab's panel.

use tandem_core::TabId;

use super::Browser;

impl Browser {
    /// Sets the line that says what the agent in `tab` is doing. Returns true when
    /// it changed. A tab no agent owns is left alone.
    pub fn set_agent_task(&mut self, tab: TabId, task: &str) -> bool {
        let Some(agent) = self.tab_mut(tab).ok().and_then(|t| t.agent.as_mut()) else {
            return false;
        };
        if agent.task.as_deref() == Some(task) {
            return false;
        }
        agent.task = Some(task.to_owned());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_tab_keeps_the_latest_task() {
        let mut b = Browser::new("Personal");
        let tab = b.open_agent_tab("claude", "https://a.test/", "");
        assert_eq!(b.tab(tab).unwrap().agent.as_ref().unwrap().task, None);

        assert!(b.set_agent_task(tab, "Booking a table"));
        assert!(!b.set_agent_task(tab, "Booking a table"));
        assert!(b.set_agent_task(tab, "Paying for it"));
        let task = b.tab(tab).unwrap().agent.as_ref().unwrap().task.clone();
        assert_eq!(task.as_deref(), Some("Paying for it"));
    }

    #[test]
    fn a_tab_of_yours_has_no_task() {
        let mut b = Browser::new("Personal");
        let tab = b.open_tab("https://b.test/", "");
        assert!(!b.set_agent_task(tab, "Booking a table"));
        assert!(!b.set_agent_task(TabId::new(), "Booking a table"));
    }
}
