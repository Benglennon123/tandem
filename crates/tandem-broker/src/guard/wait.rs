//! Waiting for the human to answer what an agent's tabs hold, so the agent's call
//! returns with the answer instead of ending its turn.

use std::time::Duration;

use tandem_core::{AgentId, Control, TabId};

use crate::Broker;

/// How often the wait looks at the tabs again.
const POLL: Duration = Duration::from_millis(100);

/// What became of the asks an agent waited on.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Answers {
    /// What the human chose, one line per tab, such as "the human allowed click
    /// "Send", and it ran".
    pub answered: Vec<String>,
    /// What still waits for the human when the wait ran out, such as `click "Send"`.
    pub waiting: Vec<String>,
}

impl Answers {
    /// True when nothing was waited on.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.answered.is_empty() && self.waiting.is_empty()
    }
}

impl Broker {
    /// The agent's tabs that wait for the human to approve something.
    #[must_use]
    pub fn awaiting_approval(&self, agent: AgentId) -> Vec<TabId> {
        self.state()
            .tabs
            .iter()
            .filter(|(_, e)| {
                e.owner == agent && matches!(e.control, Control::AwaitingApproval { .. })
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// Waits up to `limit` for the human to answer what `tabs` hold, and says what
    /// they chose. Each answer is told here, not again in the next result.
    pub async fn wait_for_answers(&self, mut tabs: Vec<TabId>, limit: Duration) -> Answers {
        let mut answers = Answers::default();
        if tabs.is_empty() {
            return answers;
        }
        tracing::info!(tabs = tabs.len(), "waiting for the human to answer");
        let deadline = tokio::time::Instant::now() + limit;
        loop {
            tabs.retain(|&tab| match self.settled(tab) {
                Some(line) => {
                    answers.answered.push(line);
                    false
                }
                None => true,
            });
            if tabs.is_empty() || tokio::time::Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(POLL).await;
        }
        let state = self.state();
        for tab in tabs {
            if let Some(Control::AwaitingApproval { ask }) =
                state.tabs.get(&tab).map(|e| &e.control)
            {
                answers.waiting.push(ask.what.clone());
            }
        }
        answers
    }

    /// What became of `tab`'s ask, once it no longer waits. `None` while it waits.
    fn settled(&self, tab: TabId) -> Option<String> {
        let mut state = self.state();
        let Some(entry) = state.tabs.get_mut(&tab) else {
            return Some(format!("tab {tab} was closed before the human answered"));
        };
        match entry.control {
            Control::AwaitingApproval { .. } => None,
            Control::Human | Control::Kept => Some(entry.outcome.take().unwrap_or_else(|| {
                format!("the human took over tab {tab}. Wait for them to hand it back")
            })),
            Control::Agent | Control::AwaitingHuman { .. } => Some(
                entry
                    .outcome
                    .take()
                    .unwrap_or_else(|| format!("tab {tab} no longer waits for the human")),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use tandem_core::{Action, Answer, NodeRef, Snapshot, SnapshotNode, SnapshotOptions};
    use url::Url;

    use super::*;
    use crate::BrokerError;
    use crate::test_engine::Recorder;

    async fn held() -> (Arc<Broker>, AgentId, TabId) {
        let engine = Recorder::default();
        engine.set_snapshot(Snapshot {
            nodes: vec![SnapshotNode {
                node_ref: Some(NodeRef::from("e1")),
                role: "button".into(),
                name: "Send".into(),
                states: Vec::new(),
                value: None,
                url: None,
                options: Vec::new(),
                children: Vec::new(),
            }],
            ..Snapshot::default()
        });
        let b = Arc::new(Broker::new().with_backend(Arc::new(engine)));
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        let url = Url::parse("https://mail.example/inbox").unwrap();
        b.act(agent, tab, Action::Navigate { url }).await.unwrap();
        b.snapshot(agent, tab, SnapshotOptions::default())
            .await
            .unwrap();
        let click: Action =
            serde_json::from_value(json!({ "kind": "click", "ref": "e1" })).unwrap();
        assert!(matches!(
            b.act(agent, tab, click).await,
            Err(BrokerError::NeedsApproval { .. })
        ));
        (b, agent, tab)
    }

    #[tokio::test]
    async fn nothing_held_returns_at_once() {
        let b = Broker::new().with_backend(Arc::new(Recorder::default()));
        let agent = AgentId::new();
        b.open_tab(agent).await.unwrap();
        let answers = b
            .wait_for_answers(b.awaiting_approval(agent), Duration::from_secs(60))
            .await;
        assert!(answers.is_empty());
    }

    #[tokio::test]
    async fn the_wait_ends_with_the_humans_answer() {
        let (b, agent, tab) = held().await;
        assert_eq!(b.awaiting_approval(agent), vec![tab]);
        let human = Arc::clone(&b);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            human.answer(tab, Answer::Once).await.unwrap();
        });
        let answers = b.wait_for_answers(vec![tab], Duration::from_secs(10)).await;
        assert_eq!(answers.answered.len(), 1, "{answers:?}");
        assert!(answers.answered[0].contains("allowed"), "{answers:?}");
        assert!(answers.waiting.is_empty());
        // Told once, not again in the tab list.
        let info = b.all_tabs().into_iter().find(|t| t.id == tab).unwrap();
        assert_eq!(info.note, None);
    }

    #[tokio::test]
    async fn a_denial_ends_the_wait_too() {
        let (b, _, tab) = held().await;
        let human = Arc::clone(&b);
        tokio::spawn(async move { human.answer(tab, Answer::Deny).await.unwrap() });
        let answers = b.wait_for_answers(vec![tab], Duration::from_secs(10)).await;
        assert!(answers.answered[0].contains("did not allow"), "{answers:?}");
    }

    #[tokio::test]
    async fn an_unanswered_ask_is_still_waiting_at_the_limit() {
        let (b, _, tab) = held().await;
        let answers = b
            .wait_for_answers(vec![tab], Duration::from_millis(50))
            .await;
        assert!(answers.answered.is_empty());
        assert_eq!(answers.waiting, vec!["click \"Send\"".to_owned()]);
    }
}
