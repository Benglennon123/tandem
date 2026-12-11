//! An agent's scripts do not stay on a page where the human signs in. See ADR 0073.
//!
//! A script an agent ran goes on running in the page's document. When the human gains
//! the tab, by a request, a takeover or the agent letting go, the engine loads a sign-in
//! page the agent scripted again. A tailor the agent tried counts as a script, and is
//! taken off. A tab no script ran in is left alone.
//!
//! Pages that opened one another can reach each other's fields. So while the human has
//! one tab, no agent's script runs in a popup of it, or in the tab that opened it.

use std::collections::HashMap;
use std::time::Duration;

use tandem_core::{Control, TabId};
use tandem_engine::Page;

use crate::tab::TabEntry;
use crate::{Broker, PageHandle};

/// How long the page may take once no call holds it, before the human gets it as it is.
const WAIT: Duration = if cfg!(test) {
    Duration::from_millis(20)
} else {
    Duration::from_secs(10)
};

impl Broker {
    /// Rids a tab the human now controls of the agent's scripts. Call it after
    /// [`Broker::request_human`] or [`Broker::human_takeover`].
    pub async fn shed_scripts(&self, tab: TabId) {
        let scripted = {
            let state = self.state();
            family(&state.tabs, tab).any(|(_, t)| t.scripted)
        };
        if let (true, Ok(page)) = (scripted, self.page(tab)) {
            let mut page = page.lock().await;
            // The agent may have the tab back by now.
            let control = self.state().tabs.get(&tab).map(|t| t.control.clone());
            if control.is_some_and(|c| c != Control::Agent) {
                shed(&mut **page).await;
            }
        }
    }
}

/// The tab whose page opened `tab`'s, and so on up to the first.
fn first_opener(tabs: &HashMap<TabId, TabEntry>, tab: TabId) -> TabId {
    let mut at = tab;
    // An opener is always older than what it opened, so this ends.
    while let Some(opener) = tabs.get(&at).and_then(|t| t.opener) {
        at = opener;
    }
    at
}

/// `tab` and every tab its page can reach through openers.
fn family(tabs: &HashMap<TabId, TabEntry>, tab: TabId) -> impl Iterator<Item = (TabId, &TabEntry)> {
    let first = first_opener(tabs, tab);
    tabs.iter()
        .filter(move |(id, _)| first_opener(tabs, **id) == first)
        .map(|(id, entry)| (*id, entry))
}

/// A tab the human has that a script in `tab` could read: `tab` itself or one related to
/// it through openers.
pub(crate) fn human_in_reach(tabs: &HashMap<TabId, TabEntry>, tab: TabId) -> Option<TabId> {
    family(tabs, tab)
        .find(|(_, t)| t.human_holds())
        .map(|(id, _)| id)
}

/// A script may hold the page for as long as [`WAIT`], so the caller waits for the page
/// first and the time counts from there.
async fn shed(page: &mut dyn Page) {
    let done = tokio::time::timeout(WAIT, page.shed_scripts()).await;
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
                shed(&mut **page.lock().await).await;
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
    async fn no_script_runs_in_a_popup_while_the_human_has_its_opener() {
        let engine = Recorder::default();
        let b = Broker::new()
            .with_backend(Arc::new(engine.clone()))
            .with_approvals(false);
        let agent = AgentId::new();
        let opener = b.open_tab(agent).await.unwrap();
        engine.open_popup(0, None);
        let other = b.open_tab(agent).await.unwrap();
        let popup = b
            .tabs(agent)
            .into_iter()
            .find(|t| t.opener == Some(opener))
            .unwrap()
            .id;
        let script = || Evaluate::new(Script::Expression("1".to_owned()), vec![]).unwrap();
        b.evaluate(agent, popup, script()).await.unwrap();

        b.human_takeover(opener).unwrap();
        assert!(matches!(
            b.evaluate(agent, popup, script()).await,
            Err(crate::BrokerError::Paused { tab }) if tab == opener
        ));
        // The popup can still be read, and an unrelated tab runs scripts.
        let look = tandem_core::SnapshotOptions::default();
        b.snapshot(agent, popup, look).await.unwrap();
        b.evaluate(agent, other, script()).await.unwrap();
        // The opener ran no script, but its popup did, so the engine is asked.
        b.shed_scripts(opener).await;
        assert!(at(&engine.calls(), "shed_scripts").is_some());

        b.hand_back(opener).unwrap();
        b.evaluate(agent, popup, script()).await.unwrap();
    }

    #[tokio::test]
    async fn a_takeover_sheds_after_the_script_that_holds_the_page() {
        let (b, calls, _, tab) = tab(true).await;
        let b = Arc::new(b);
        let held = b.page(tab).unwrap().lock_owned().await;
        b.human_takeover(tab).unwrap();
        let shed = tokio::spawn({
            let b = Arc::clone(&b);
            async move { b.shed_scripts(tab).await }
        });
        tokio::time::sleep(WAIT * 2).await;
        drop(held);
        shed.await.unwrap();
        assert!(at(&calls, "shed_scripts").is_some());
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
