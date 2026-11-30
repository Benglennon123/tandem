//! Agent tabs the agent left: it finished or disconnected.
//!
//! The tab stays open where it was, in the agent group, and is the human's now. It
//! keeps its trail and replay, so the human can look through what happened. It shows
//! "done", with no dot, no outline and nothing to hand back. See ADR 0040.

use tandem_core::{Control, TabId};

use super::Browser;
use crate::model::trail::Entry;

impl Browser {
    /// The agent let go of a tab it opened. It is the human's now, still open and
    /// done. Returns false, and changes nothing, for a tab no agent opened, a taken
    /// tab, or one already done.
    pub fn agent_done(&mut self, tab: TabId) -> bool {
        let Ok(t) = self.tab_mut(tab) else {
            return false;
        };
        let Some(agent) = t.agent.as_mut().filter(|a| !a.taken && !a.done) else {
            return false;
        };
        agent.done = true;
        // Not "you took over": the human did nothing. The trail says it once.
        agent.control = Control::Human;
        agent.trail.push(Entry::Done);
        tracing::debug!(%tab, "agent done with its tab");
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PageInput;
    use crate::model::agents::status_line;

    fn agent_tab() -> (Browser, TabId) {
        let mut b = Browser::new("Personal");
        let tab = b.open_agent_tab("claude", "https://a.test/", "");
        (b, tab)
    }

    fn lines(b: &Browser, tab: TabId) -> Vec<String> {
        let agent = b.tab(tab).and_then(|t| t.agent.as_ref()).unwrap();
        agent
            .trail
            .lines(&agent.name, false)
            .into_iter()
            .map(|l| l.text)
            .collect()
    }

    #[test]
    fn a_done_tab_stays_open_in_the_agent_group_with_its_trail() {
        let (mut b, tab) = agent_tab();
        b.push_step(tab, tandem_core::trail::Step::Read).unwrap();
        assert!(b.agent_done(tab));

        let t = b.tab(tab).unwrap();
        assert!(t.in_agent_group());
        let agent = t.agent.as_ref().unwrap();
        assert!(agent.done);
        assert_eq!(agent.control, Control::Human);
        assert_eq!(status_line(agent), "claude · done");
        assert_eq!(
            lines(&b, tab),
            ["claude opened this tab", "read the page", "claude is done"]
        );
        // Once only.
        assert!(!b.agent_done(tab));
        assert_eq!(lines(&b, tab).len(), 3);
    }

    #[test]
    fn a_done_tab_has_nothing_to_hand_back_and_no_takeover_to_report() {
        let (mut b, tab) = agent_tab();
        b.agent_done(tab);
        let agent = b.tab(tab).and_then(|t| t.agent.as_ref()).unwrap();
        assert_eq!(agent.pill_next(), None);
        assert_eq!(b.human_input(tab, PageInput::MouseDown), None);
    }

    #[test]
    fn a_tab_you_took_over_or_one_waiting_on_you_is_done_too() {
        let (mut b, tab) = agent_tab();
        b.set_control(
            tab,
            Control::AwaitingHuman {
                reason: "sign in".into(),
            },
        )
        .unwrap();
        assert!(b.agent_done(tab));
        let agent = b.tab(tab).and_then(|t| t.agent.as_ref()).unwrap();
        assert_eq!(agent.control, Control::Human);
        assert_eq!(status_line(agent), "claude · done");
    }

    #[test]
    fn only_tabs_an_agent_opened_are_done() {
        let mut b = Browser::new("Personal");
        let own = b.open_tab("https://mail.test/", "Mail");
        assert!(!b.agent_done(own));
        assert!(b.tab(own).unwrap().agent.is_none());
        b.take_for_agent(own, "claude").unwrap();
        assert!(!b.agent_done(own));
        assert!(!b.agent_done(TabId::new()));
    }

    #[test]
    fn the_pill_hands_over_while_the_agent_is_still_there() {
        let (mut b, tab) = agent_tab();
        let next = |b: &Browser| b.tab(tab).and_then(|t| t.agent.as_ref())?.pill_next();
        assert_eq!(next(&b), Some(Control::Human));
        b.set_control(tab, Control::Human).unwrap();
        assert_eq!(next(&b), Some(Control::Agent));
    }
}
