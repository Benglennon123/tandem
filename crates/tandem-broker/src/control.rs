//! Handoff and takeover on [`Broker`].
//!
//! The broker's record of who controls a tab is the only one. Every change, made by
//! the agent, the human or the page, goes to the [`ControlHook`], so the chrome shows
//! the same state the broker enforces.

use std::sync::Arc;

use tandem_core::{AgentId, Control, LogEntry, TabId};

use crate::{Broker, BrokerError, State, lock_state};

/// Hears every change of who controls a tab. It runs with the broker locked, so it
/// must not call the broker. Post the work elsewhere, as the shell does to the chrome.
pub type ControlHook = Arc<dyn Fn(TabId, Control) + Send + Sync>;

/// Tells the page and the hook who controls `tab` now.
pub(crate) fn notify(state: &State, tab: TabId) {
    if let Some(entry) = state.tabs.get(&tab) {
        if entry.human_holds() {
            entry.hold.human_took();
        } else {
            entry.hold.human_left();
        }
    }
    if let (Some(hook), Some(entry)) = (&state.on_control, state.tabs.get(&tab)) {
        hook(tab, entry.control.clone());
    }
}

impl Broker {
    /// Sends every change of who controls a tab to `hook`. See [`ControlHook`].
    #[must_use]
    pub fn with_control_hook(self, hook: ControlHook) -> Self {
        lock_state(&self.state).on_control = Some(hook);
        self
    }

    /// The agent asks for the human. The tab pauses until [`Broker::hand_back`].
    ///
    /// # Errors
    /// Same as [`Broker::authorize`].
    pub fn request_human(
        &self,
        agent: AgentId,
        tab: TabId,
        reason: impl Into<String>,
    ) -> Result<(), BrokerError> {
        let reason = reason.into();
        let mut state = self.state();
        let entry = state
            .tabs
            .get_mut(&tab)
            .ok_or(BrokerError::UnknownTab(tab))?;
        entry.authorize(agent, tab)?;
        entry.control = Control::AwaitingHuman {
            reason: reason.clone(),
        };
        // Answering an older prompt of the page must not end this request.
        entry.paused_by_page = false;
        entry.asked_at = Some(std::time::Instant::now());
        notify(&state, tab);
        drop(state);
        self.log.append(
            agent,
            tab,
            LogEntry::RequestHuman {
                reason: reason.clone(),
            },
        );
        tracing::info!(%agent, %tab, %reason, "human requested");
        Ok(())
    }

    /// How long the agent's request for the human on `tab` has waited, while one
    /// is open. Read it before the hand back that ends the request.
    #[must_use]
    pub fn human_request_age(&self, tab: TabId) -> Option<std::time::Duration> {
        Some(self.state().tabs.get(&tab)?.asked_at?.elapsed())
    }

    /// The human clicked into a tab. The owning agent is paused.
    ///
    /// # Errors
    /// [`BrokerError::UnknownTab`].
    pub fn human_takeover(&self, tab: TabId) -> Result<(), BrokerError> {
        let mut state = self.state();
        let entry = state
            .tabs
            .get_mut(&tab)
            .ok_or(BrokerError::UnknownTab(tab))?;
        // Using a kept tab does not loosen the hold.
        if entry.control == Control::Kept {
            return Ok(());
        }
        crate::guard::drop_held(entry);
        entry.control = Control::Human;
        tracing::info!(%tab, owner = %entry.owner, "human took over");
        notify(&state, tab);
        Ok(())
    }

    /// The human keeps a tab. The owning agent is paused, as in a takeover, and its
    /// [`Broker::agent_hand_back`] is refused until the human hands back.
    ///
    /// # Errors
    /// [`BrokerError::UnknownTab`].
    pub fn human_keep(&self, tab: TabId) -> Result<(), BrokerError> {
        let mut state = self.state();
        let entry = state
            .tabs
            .get_mut(&tab)
            .ok_or(BrokerError::UnknownTab(tab))?;
        crate::guard::drop_held(entry);
        entry.control = Control::Kept;
        tracing::info!(%tab, owner = %entry.owner, "human kept tab");
        notify(&state, tab);
        Ok(())
    }

    /// The owning agent takes control back.
    ///
    /// It undoes the agent's own [`Broker::request_human`], or ends a takeover once
    /// the human is done but did not hand back. The human's hard blocks refuse it:
    /// a tab they keep ([`Broker::human_keep`]), or pausing or stopping the agent.
    /// Calling it while the agent already has control does nothing.
    ///
    /// # Errors
    /// [`BrokerError::UnknownTab`], [`BrokerError::NotOwner`],
    /// [`BrokerError::Paused`] for a kept tab, [`BrokerError::AgentPaused`] or
    /// [`BrokerError::Stopped`].
    pub fn agent_hand_back(&self, agent: AgentId, tab: TabId) -> Result<(), BrokerError> {
        let mut state = self.state();
        state.halts.check(agent)?;
        let entry = state
            .tabs
            .get_mut(&tab)
            .ok_or(BrokerError::UnknownTab(tab))?;
        entry.check_owner(agent, tab)?;
        match entry.control {
            Control::Agent => return Ok(()),
            // The human's hard block. Only they hand it back.
            Control::Kept => return Err(BrokerError::Paused { tab }),
            // The human took over and did not hand back, or the agent asked and no
            // longer needs them. Either way the agent takes it back.
            Control::Human | Control::AwaitingHuman { .. } => {
                entry.control = Control::Agent;
                entry.asked_at = None;
            }
            // The agent takes back what it asked to do. Nothing runs.
            Control::AwaitingApproval { .. } => {
                entry.held = None;
                entry.control = Control::Agent;
            }
        }
        entry.scrub += 1;
        notify(&state, tab);
        drop(state);
        self.log.append(agent, tab, LogEntry::HandBack);
        tracing::info!(%agent, %tab, "agent took control back");
        Ok(())
    }

    /// The human is done. Control returns to the owning agent.
    ///
    /// # Errors
    /// [`BrokerError::UnknownTab`].
    pub fn hand_back(&self, tab: TabId) -> Result<(), BrokerError> {
        let mut state = self.state();
        let entry = state
            .tabs
            .get_mut(&tab)
            .ok_or(BrokerError::UnknownTab(tab))?;
        crate::guard::drop_held(entry);
        entry.control = Control::Agent;
        entry.asked_at = None;
        entry.scrub += 1;
        tracing::info!(%tab, owner = %entry.owner, "handed back to agent");
        notify(&state, tab);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    //! The human takes over an agent's tab, every agent call pauses, and the agent
    //! carries on once the human hands back.

    use std::sync::Arc;

    use tandem_core::{Action, SnapshotOptions};
    use url::Url;

    use super::*;
    use crate::test_engine::Recorder;

    fn broker() -> Broker {
        Broker::new().with_backend(Arc::new(Recorder::default()))
    }

    fn page(path: &str) -> Action {
        Action::Navigate {
            url: Url::parse(&format!("https://example.com/{path}")).unwrap(),
        }
    }

    fn click() -> Action {
        serde_json::from_value(serde_json::json!({ "kind": "click", "ref": "e1" })).unwrap()
    }

    fn is_paused<T: std::fmt::Debug>(result: Result<T, BrokerError>, tab: TabId) -> bool {
        matches!(result, Err(BrokerError::Paused { tab: t }) if t == tab)
    }

    fn control(b: &Broker, tab: TabId) -> Control {
        b.all_tabs()
            .into_iter()
            .find(|t| t.id == tab)
            .map(|t| t.control)
            .unwrap()
    }

    #[tokio::test]
    async fn human_takeover_pauses_the_agent_until_the_human_hands_back() {
        let b = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.act(agent, tab, page("one")).await.unwrap();
        assert!(
            b.snapshot(agent, tab, SnapshotOptions::default())
                .await
                .is_ok()
        );
        let logged = b.log().for_agent(agent).len();

        // The shell saw the human click in the page.
        b.human_takeover(tab).unwrap();
        assert_eq!(control(&b, tab), Control::Human);

        // Every agent call is refused while the human drives.
        assert!(is_paused(
            b.snapshot(agent, tab, SnapshotOptions::default()).await,
            tab
        ));
        assert!(is_paused(b.act(agent, tab, page("elsewhere")).await, tab));
        assert!(is_paused(b.act(agent, tab, click()).await, tab));
        assert!(is_paused(b.request_human(agent, tab, "help"), tab));
        assert_eq!(control(&b, tab), Control::Human);
        assert_eq!(
            b.log().for_agent(agent).len(),
            logged,
            "refused calls are not logged"
        );

        // More input from the human changes nothing.
        b.human_takeover(tab).unwrap();
        assert_eq!(control(&b, tab), Control::Human);

        // The human hands back from the pill. The agent carries on.
        b.hand_back(tab).unwrap();
        assert_eq!(control(&b, tab), Control::Agent);
        b.act(agent, tab, page("two")).await.unwrap();
        assert!(
            b.snapshot(agent, tab, SnapshotOptions::default())
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn human_input_during_a_handoff_becomes_a_takeover() {
        let b = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();

        assert_eq!(b.human_request_age(tab), None);
        b.request_human(agent, tab, "captcha").unwrap();
        assert!(b.human_request_age(tab).is_some());
        b.human_takeover(tab).unwrap();
        assert_eq!(control(&b, tab), Control::Human);
        // The request stays open until the tab is handed back.
        assert!(b.human_request_age(tab).is_some());

        b.hand_back(tab).unwrap();
        assert_eq!(b.human_request_age(tab), None);
        assert!(
            b.snapshot(agent, tab, SnapshotOptions::default())
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn the_agent_takes_a_tab_back_unless_the_human_paused_it() {
        let b = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.request_human(agent, tab, "captcha").unwrap();
        b.human_takeover(tab).unwrap();

        // The hard block: a paused agent cannot take it back.
        b.pause_agent(agent);
        assert!(matches!(
            b.agent_hand_back(agent, tab),
            Err(BrokerError::AgentPaused)
        ));
        assert_eq!(control(&b, tab), Control::Human);

        // By default it can, and the request ends.
        b.resume_agent(agent);
        b.agent_hand_back(agent, tab).unwrap();
        assert_eq!(control(&b, tab), Control::Agent);
        assert_eq!(b.human_request_age(tab), None);
        b.act(agent, tab, page("on")).await.unwrap();
    }

    #[tokio::test]
    async fn a_kept_tab_waits_for_the_human() {
        let b = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.human_keep(tab).unwrap();
        assert!(is_paused(b.act(agent, tab, click()).await, tab));
        assert!(is_paused(b.agent_hand_back(agent, tab), tab));
        // Clicking in the page keeps the hold.
        b.human_takeover(tab).unwrap();
        assert_eq!(control(&b, tab), Control::Kept);

        b.hand_back(tab).unwrap();
        assert_eq!(control(&b, tab), Control::Agent);
        b.act(agent, tab, page("on")).await.unwrap();
    }

    #[test]
    fn takeover_of_an_unknown_tab_fails() {
        let b = broker();
        let tab = TabId::new();
        assert!(matches!(
            b.human_takeover(tab),
            Err(BrokerError::UnknownTab(t)) if t == tab
        ));
    }

    #[tokio::test]
    async fn takeover_leaves_other_agents_tabs_alone() {
        let b = broker();
        let (alice, bob) = (AgentId::new(), AgentId::new());
        let taken = b.open_tab(alice).await.unwrap();
        let free = b.open_tab(bob).await.unwrap();

        b.human_takeover(taken).unwrap();
        assert!(is_paused(
            b.snapshot(alice, taken, SnapshotOptions::default()).await,
            taken
        ));
        assert!(
            b.snapshot(bob, free, SnapshotOptions::default())
                .await
                .is_ok()
        );
        assert_eq!(control(&b, free), Control::Agent);
    }

    #[tokio::test]
    async fn every_control_change_reaches_the_hook() {
        let seen: Arc<std::sync::Mutex<Vec<Control>>> = Arc::default();
        let hook: ControlHook = Arc::new({
            let seen = Arc::clone(&seen);
            move |_, control| seen.lock().unwrap().push(control)
        });
        let b = broker().with_control_hook(hook);
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.request_human(agent, tab, "2FA code").unwrap();
        b.agent_hand_back(agent, tab).unwrap();
        b.human_takeover(tab).unwrap();
        b.hand_back(tab).unwrap();
        b.page_needs_human(tab, "Allow camera?").unwrap();
        b.page_resolved(tab).unwrap();
        let awaiting = |reason: &str| Control::AwaitingHuman {
            reason: reason.to_owned(),
        };
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                awaiting("2FA code"),
                Control::Agent,
                Control::Human,
                Control::Agent,
                awaiting("Allow camera?"),
                Control::Agent,
            ]
        );
    }

    #[tokio::test]
    async fn the_page_knows_the_human_has_it_until_it_is_cleared() {
        let engine = Recorder::default();
        let b = Broker::new().with_backend(Arc::new(engine.clone()));
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        let hold = engine.owner(0).hold;
        let state = || (hold.human_drives(), hold.is_private());
        assert_eq!(state(), (false, false));

        // Answering the page's own prompt does not make the tab the human's.
        b.page_needs_human(tab, "Allow camera?").unwrap();
        assert_eq!(state(), (false, false));
        b.page_resolved(tab).unwrap();

        for asked in [true, false] {
            if asked {
                b.request_human(agent, tab, "sign in").unwrap();
            } else {
                b.human_takeover(tab).unwrap();
            }
            assert_eq!(state(), (true, true));
            b.hand_back(tab).unwrap();
            assert_eq!(state(), (false, true), "not the agent's to read yet");
            let look = SnapshotOptions::default();
            b.snapshot(agent, tab, look).await.unwrap();
            assert_eq!(state(), (false, false));
        }
        b.agent_gone(agent);
        assert_eq!(state(), (true, true));
    }

    #[tokio::test]
    async fn a_request_for_the_human_outlives_an_older_prompt() {
        let b = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.page_needs_human(tab, "Allow camera?").unwrap();
        b.hand_back(tab).unwrap();
        b.request_human(agent, tab, "sign in").unwrap();
        b.page_resolved(tab).unwrap();
        assert!(matches!(control(&b, tab), Control::AwaitingHuman { .. }));
    }
}
