//! Passwords the human filled stay the human's.
//!
//! A tab changes hands when an agent takes it from the human, and when the human hands
//! it back after a sign-in or a takeover. While the human had it, they or their
//! password manager may have filled a password field. Before the agent's next call on
//! the page, its password fields are emptied, so no script, snapshot or screenshot of
//! the agent's can read one.
//!
//! If clearing fails, the call is refused and the next one tries again. Only going to
//! another page and answering a dialog go ahead, since an agent needs them to get out of
//! a page that cannot be cleared, and neither reads the page first.
//!
//! A call may wait long for the page, behind another call or while it is cleared. The
//! human may take the tab meanwhile, so who controls it is checked again once the page
//! is the call's own.

use tandem_core::{Action, AgentId, Control, TabId};
use tandem_engine::Page;
use tokio::sync::OwnedMutexGuard;

use crate::{Broker, BrokerError};

/// What the agent's call can do with a password still on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reads {
    /// It runs the agent's own code in the page, which could read a field's value and
    /// may go on running after the call.
    Values,
    /// It runs the agent's own code where it can read a field's value but change
    /// nothing, and is gone after the call.
    ValuesOnly,
    /// It acts, or reads the page the way a person would see it.
    Shown,
    /// It leaves the page or answers its dialog.
    Nothing,
}

impl Reads {
    /// What running `action` can do.
    pub(crate) fn of(action: &Action) -> Self {
        match action {
            Action::Navigate { .. } | Action::HandleDialog { .. } => Self::Nothing,
            _ => Self::Shown,
        }
    }
}

/// On whose word a call runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum By {
    /// The agent's own call.
    Agent(AgentId),
    /// The human allowed an action the broker held.
    Approved,
}

impl Broker {
    /// Locks a tab's page for an agent's call, first clearing its password fields if
    /// the agent gained control since the last call. Fails if the human took the tab
    /// while the call waited.
    pub(crate) async fn agent_page(
        &self,
        by: By,
        tab: TabId,
        reads: Reads,
    ) -> Result<OwnedMutexGuard<Box<dyn Page>>, BrokerError> {
        let mut page = self.page(tab)?.lock_owned().await;
        loop {
            let due = self.still_allowed(by, tab, reads)?;
            if due == 0 {
                return Ok(page);
            }
            match page.clear_secrets().await {
                Ok(()) => {
                    // Not set to zero: the tab may have changed hands again meanwhile.
                    if let Some(entry) = self.state().tabs.get_mut(&tab) {
                        entry.scrub = entry.scrub.saturating_sub(due);
                        if entry.scrub == 0 {
                            entry.hold.cleared();
                        }
                    }
                    tracing::debug!(%tab, "cleared password fields before the agent's call");
                }
                Err(error) if reads == Reads::Nothing => {
                    tracing::debug!(%tab, %error, "password fields not cleared yet. will try again");
                    self.still_allowed(by, tab, reads)?;
                    return Ok(page);
                }
                Err(error) => {
                    tracing::info!(%tab, %error, "call refused. password fields not cleared yet");
                    return Err(BrokerError::Engine(error));
                }
            }
        }
    }

    /// Checks that the call may still run, and returns how many times the tab came to
    /// the agent since its page was last cleared. Code about to run in a cleared page is
    /// noted under the same lock, so a takeover from here on sees it.
    fn still_allowed(&self, by: By, tab: TabId, reads: Reads) -> Result<u32, BrokerError> {
        let mut state = self.state();
        if let By::Agent(agent) = by {
            state.halts.check(agent)?;
        }
        let in_reach = crate::scripts::human_in_reach(&state.tabs, tab);
        let entry = state
            .tabs
            .get_mut(&tab)
            .ok_or(BrokerError::UnknownTab(tab))?;
        match by {
            By::Agent(agent) => entry.authorize(agent, tab)?,
            By::Approved => {
                if matches!(
                    entry.control,
                    Control::Human | Control::Kept | Control::AwaitingHuman { .. }
                ) {
                    return Err(BrokerError::Paused { tab });
                }
            }
        }
        if matches!(reads, Reads::Values | Reads::ValuesOnly)
            && let Some(tab) = in_reach
        {
            return Err(BrokerError::Paused { tab });
        }
        if reads == Reads::Values && entry.scrub == 0 {
            entry.scripted = true;
        }
        Ok(entry.scrub)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tandem_core::{Action, AgentId, Evaluate, Script, SnapshotOptions, TabId};

    use crate::test_engine::Recorder;
    use crate::{Broker, BrokerError};

    fn broker() -> (Broker, crate::test_engine::Calls) {
        let engine = Recorder::default();
        let calls = engine.calls();
        (Broker::new().with_backend(Arc::new(engine)), calls)
    }

    fn clears(calls: &crate::test_engine::Calls) -> usize {
        calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| *c == "clear_secrets")
            .count()
    }

    async fn look(b: &Broker, agent: AgentId, tab: tandem_core::TabId) {
        b.snapshot(agent, tab, SnapshotOptions::default())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_tab_the_agent_opened_is_never_cleared() {
        let (b, calls) = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        look(&b, agent, tab).await;
        assert_eq!(clears(&calls), 0);
    }

    #[tokio::test]
    async fn handing_back_clears_once_before_the_next_call() {
        let (b, calls) = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.request_human(agent, tab, "sign in").unwrap();
        b.hand_back(tab).unwrap();
        look(&b, agent, tab).await;
        look(&b, agent, tab).await;
        assert_eq!(clears(&calls), 1);
        let order: Vec<String> = calls.lock().unwrap().clone();
        let clear = order.iter().position(|c| c == "clear_secrets").unwrap();
        let first_look = order.iter().position(|c| c == "snapshot").unwrap();
        assert!(clear < first_look, "{order:?}");
    }

    #[tokio::test]
    async fn the_agent_taking_back_its_request_clears_too() {
        let (b, calls) = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.request_human(agent, tab, "sign in").unwrap();
        b.agent_hand_back(agent, tab).unwrap();
        look(&b, agent, tab).await;
        assert_eq!(clears(&calls), 1);
    }

    #[tokio::test]
    async fn a_takeover_handed_back_clears() {
        let (b, calls) = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.human_takeover(tab).unwrap();
        assert!(matches!(
            b.snapshot(agent, tab, SnapshotOptions::default()).await,
            Err(BrokerError::Paused { .. })
        ));
        b.hand_back(tab).unwrap();
        look(&b, agent, tab).await;
        assert_eq!(clears(&calls), 1);
    }

    fn script() -> Evaluate {
        Evaluate::new(Script::Expression("1".to_owned()), vec![]).unwrap()
    }

    fn ran(calls: &crate::test_engine::Calls, what: &str) -> bool {
        calls.lock().unwrap().iter().any(|c| c.starts_with(what))
    }

    /// A call of the agent's that waits for the page, which another call holds.
    async fn waiting(
        b: &Arc<Broker>,
        agent: AgentId,
        tab: TabId,
    ) -> (
        tokio::sync::OwnedMutexGuard<Box<dyn tandem_engine::Page>>,
        tokio::task::JoinHandle<Result<serde_json::Value, BrokerError>>,
    ) {
        let held = b.page(tab).unwrap().lock_owned().await;
        let call = tokio::spawn({
            let b = Arc::clone(b);
            async move { b.evaluate(agent, tab, script()).await }
        });
        // The test runs on one thread, so the call gets as far as the page's lock.
        tokio::task::yield_now().await;
        (held, call)
    }

    #[tokio::test]
    async fn a_call_that_waited_does_not_run_once_the_human_has_the_tab() {
        for asked in [true, false] {
            let (b, calls) = broker();
            let b = Arc::new(b.with_approvals(false));
            let agent = AgentId::new();
            let tab = b.open_tab(agent).await.unwrap();
            let (held, call) = waiting(&b, agent, tab).await;
            if asked {
                b.request_human(agent, tab, "sign in").unwrap();
            } else {
                b.human_takeover(tab).unwrap();
            }
            drop(held);
            let result = call.await.unwrap();
            assert!(
                matches!(result, Err(BrokerError::Paused { .. })),
                "{result:?}"
            );
            assert!(!ran(&calls, "evaluate"));
        }
    }

    #[tokio::test]
    async fn a_call_that_waited_does_not_run_once_the_agent_let_go() {
        let (b, calls) = broker();
        let b = Arc::new(b.with_approvals(false));
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        let (held, call) = waiting(&b, agent, tab).await;
        b.stop_agent(agent);
        drop(held);
        assert!(call.await.unwrap().is_err());
        assert!(!ran(&calls, "evaluate"));
    }

    #[tokio::test]
    async fn a_page_that_cannot_be_cleared_is_not_read() {
        let engine = Recorder::default();
        engine.fail_clears(true);
        let calls = engine.calls();
        let b = Broker::new()
            .with_backend(Arc::new(engine.clone()))
            .with_approvals(false);
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.human_takeover(tab).unwrap();
        b.hand_back(tab).unwrap();

        assert!(b.evaluate(agent, tab, script()).await.is_err());
        let look = b.snapshot(agent, tab, SnapshotOptions::default()).await;
        assert!(look.is_err());
        assert!(b.act(agent, tab, Action::Back).await.is_err());
        for call in ["evaluate", "snapshot", "back"] {
            assert!(!ran(&calls, call), "{call}");
        }
        // Leaving the page still works, and the next one is cleared before it is read.
        let url = url::Url::parse("https://example.com/").unwrap();
        b.act(agent, tab, Action::Navigate { url }).await.unwrap();
        engine.fail_clears(false);
        let before = clears(&calls);
        self::look(&b, agent, tab).await;
        assert_eq!(clears(&calls), before + 1);
    }
}
