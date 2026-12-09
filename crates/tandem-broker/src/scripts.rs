//! An agent's scripts do not stay on a page where the human signs in. See ADR 0073.
//!
//! A script an agent ran goes on running in the page's document. When the human gains
//! the tab, by a request, a takeover or the agent letting go, the engine loads a sign-in
//! page the agent scripted again. A tab no script ran in is left alone.

use std::time::Duration;

use tandem_core::TabId;

use crate::{Broker, PageHandle};

/// How long the page may take, before the human gets it as it is.
const WAIT: Duration = Duration::from_secs(10);

impl Broker {
    /// Rids a tab the human now controls of the agent's scripts. Call it after
    /// [`Broker::request_human`] or [`Broker::human_takeover`].
    pub async fn shed_scripts(&self, tab: TabId) {
        let scripted = self.state().tabs.get(&tab).is_some_and(|t| t.scripted);
        if let (true, Ok(page)) = (scripted, self.page(tab)) {
            shed(&page).await;
        }
    }
}

async fn shed(page: &PageHandle) {
    let done = tokio::time::timeout(WAIT, async { page.lock().await.shed_scripts().await }).await;
    match done {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::warn!(%error, "an agent's script may still run in the page"),
        Err(_) => tracing::warn!("the page did not load again in time"),
    }
}

/// Lets go of a page, which hands its tab to the human. One the agent scripted is rid
/// of the scripts first.
pub(crate) fn let_go(page: PageHandle, scripted: bool) {
    match tokio::runtime::Handle::try_current() {
        Ok(runtime) if scripted => {
            runtime.spawn(async move {
                shed(&page).await;
                drop(page);
            });
        }
        _ => drop(page),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tandem_core::{AgentId, Evaluate, Script};

    use super::*;
    use crate::test_engine::{Calls, Recorder};

    async fn tab(scripted: bool) -> (Broker, Calls, AgentId, TabId) {
        let engine = Recorder::default();
        let calls = engine.calls();
        let b = Broker::new()
            .with_backend(Arc::new(engine))
            .with_approvals(false);
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        if scripted {
            let script = Evaluate::new(Script::Expression("1".to_owned()), vec![]).unwrap();
            b.evaluate(agent, tab, script).await.unwrap();
        }
        (b, calls, agent, tab)
    }

    fn at(calls: &Calls, what: &str) -> Option<usize> {
        calls.lock().unwrap().iter().position(|c| c == what)
    }

    #[tokio::test]
    async fn only_a_scripted_tab_is_shed_for_the_human() {
        for scripted in [true, false] {
            let (b, calls, _, tab) = tab(scripted).await;
            b.human_takeover(tab).unwrap();
            b.shed_scripts(tab).await;
            assert_eq!(at(&calls, "shed_scripts").is_some(), scripted);
        }
    }

    #[tokio::test]
    async fn a_scripted_tab_is_shed_before_the_human_gets_it() {
        let (b, calls, agent, _) = tab(true).await;
        b.agent_gone(agent);
        while at(&calls, "drop").is_none() {
            tokio::task::yield_now().await;
        }
        assert!(at(&calls, "shed_scripts").unwrap() < at(&calls, "drop").unwrap());
    }
}
