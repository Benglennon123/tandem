//! The broker holds what cannot be undone until the human answers.

use std::sync::Arc;

use serde_json::json;
use tandem_core::{
    Action, AgentId, Answer, AskKind, Control, Evaluate, NodeRef, Script, Snapshot, SnapshotNode,
    SnapshotOptions,
};
use url::Url;

use super::*;
use crate::test_engine::{Calls, Recorder};

fn button(r: &str, name: &str) -> SnapshotNode {
    SnapshotNode {
        node_ref: Some(NodeRef::from(r)),
        role: "button".into(),
        name: name.into(),
        states: Vec::new(),
        value: None,
        url: None,
        options: Vec::new(),
        children: Vec::new(),
    }
}

/// A broker on a page with "Send", "Place order" and "Next", already read.
async fn on_page() -> (Broker, Calls, AgentId, TabId) {
    let engine = Recorder::default();
    engine.set_snapshot(Snapshot {
        nodes: vec![
            button("e1", "Send"),
            button("e2", "Place order"),
            button("e3", "Next"),
        ],
        ..Snapshot::default()
    });
    let calls = engine.calls();
    let b = Broker::new().with_backend(Arc::new(engine));
    let agent = AgentId::new();
    let tab = b.open_tab(agent).await.unwrap();
    let url = Url::parse("https://mail.example/inbox").unwrap();
    b.act(agent, tab, Action::Navigate { url }).await.unwrap();
    b.snapshot(agent, tab, SnapshotOptions::default())
        .await
        .unwrap();
    (b, calls, agent, tab)
}

fn click(r: &str) -> Action {
    serde_json::from_value(json!({ "kind": "click", "ref": r })).unwrap()
}

fn clicks(calls: &Calls) -> usize {
    calls
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.starts_with("click"))
        .count()
}

fn info(b: &Broker, tab: TabId) -> crate::TabInfo {
    b.all_tabs().into_iter().find(|t| t.id == tab).unwrap()
}

fn script() -> Evaluate {
    Evaluate::new(Script::Expression("document.title".into()), vec![]).unwrap()
}

#[tokio::test]
async fn a_commit_waits_for_the_human_then_runs_once_allowed() {
    let (b, calls, agent, tab) = on_page().await;

    b.act(agent, tab, click("e3")).await.unwrap();
    assert_eq!(clicks(&calls), 1);

    let held = b.act(agent, tab, click("e1")).await;
    assert!(matches!(held, Err(BrokerError::NeedsApproval { .. })));
    assert_eq!(clicks(&calls), 1, "nothing ran yet");
    let Control::AwaitingApproval { ask } = info(&b, tab).control else {
        panic!("not waiting");
    };
    assert_eq!(ask.kind, AskKind::Commit);
    assert_eq!(ask.what, "click \"Send\"");
    assert_eq!(ask.site, "mail.example");

    // While it waits, the agent can do nothing in the tab.
    assert!(matches!(
        b.act(agent, tab, click("e3")).await,
        Err(BrokerError::Paused { .. })
    ));

    b.answer(tab, Answer::Once).await.unwrap();
    assert_eq!(clicks(&calls), 2, "the broker ran the held click");
    let after = info(&b, tab);
    assert_eq!(after.control, Control::Agent);
    assert!(after.note.unwrap().contains("allowed"));

    // The next result says so once. Once means once.
    let result = b.act(agent, tab, click("e3")).await.unwrap();
    assert!(result.note.unwrap().contains("it ran"));
    assert!(matches!(
        b.act(agent, tab, click("e1")).await,
        Err(BrokerError::NeedsApproval { .. })
    ));
}

#[tokio::test]
async fn a_click_at_a_point_over_send_waits_too() {
    let (b, calls, agent, tab) = on_page().await;
    // The recording engine names its first node, "Send", under any point.
    let at: Action =
        serde_json::from_value(json!({ "kind": "click_at", "x": 812, "y": 440 })).unwrap();
    assert!(matches!(
        b.act(agent, tab, at).await,
        Err(BrokerError::NeedsApproval { what, .. }) if what == "click \"Send\""
    ));
    assert!(!calls.lock().unwrap().iter().any(|c| c == "click_at"));
}

#[tokio::test]
async fn a_denied_commit_never_runs() {
    let (b, calls, agent, tab) = on_page().await;
    let _ = b.act(agent, tab, click("e1")).await;
    b.answer(tab, Answer::Deny).await.unwrap();
    assert_eq!(clicks(&calls), 0);
    assert_eq!(info(&b, tab).control, Control::Agent);
    let result = b.act(agent, tab, click("e3")).await.unwrap();
    assert!(result.note.unwrap().contains("did not allow"));
}

#[tokio::test]
async fn allowing_a_site_lets_commits_through_but_never_payments() {
    let (b, calls, agent, tab) = on_page().await;
    let _ = b.act(agent, tab, click("e1")).await;
    b.answer(tab, Answer::Site).await.unwrap();
    b.act(agent, tab, click("e1")).await.unwrap();
    assert_eq!(clicks(&calls), 2);

    assert!(matches!(
        b.act(agent, tab, click("e2")).await,
        Err(BrokerError::NeedsApproval { .. })
    ));
    // A payment is never allowed for the site, whatever the answer says.
    b.answer(tab, Answer::Site).await.unwrap();
    assert!(matches!(
        b.act(agent, tab, click("e2")).await,
        Err(BrokerError::NeedsApproval { .. })
    ));

    // Disconnecting forgets the site, and hands the tab to the human.
    b.agent_hand_back(agent, tab).unwrap();
    assert!(!b.state().allowed.commits.is_empty());
    b.agent_gone(agent);
    assert!(b.state().allowed.commits.is_empty());
    assert!(matches!(
        b.act(agent, tab, click("e1")).await,
        Err(BrokerError::UnknownTab(_))
    ));
}

#[tokio::test]
async fn taking_over_drops_what_was_held() {
    let (b, calls, agent, tab) = on_page().await;
    let _ = b.act(agent, tab, click("e1")).await;
    b.human_takeover(tab).unwrap();
    // A late answer from a card still on screen does nothing.
    b.answer(tab, Answer::Once).await.unwrap();
    assert_eq!(clicks(&calls), 0);
    assert_eq!(info(&b, tab).control, Control::Human);
    b.hand_back(tab).unwrap();
    let result = b.act(agent, tab, click("e3")).await.unwrap();
    assert!(result.note.unwrap().contains("did not run"));
}

#[tokio::test]
async fn scripts_ask_once_per_site() {
    let (b, _, agent, tab) = on_page().await;
    assert!(matches!(
        b.evaluate(agent, tab, script()).await,
        Err(BrokerError::NeedsApproval { .. })
    ));
    let Control::AwaitingApproval { ask } = info(&b, tab).control else {
        panic!("not waiting");
    };
    assert_eq!(ask.kind, AskKind::Script);

    // Once allows the next script only.
    b.answer(tab, Answer::Once).await.unwrap();
    b.evaluate(agent, tab, script()).await.unwrap();
    assert!(b.evaluate(agent, tab, script()).await.is_err());

    // Always is kept for the site.
    b.answer(tab, Answer::Always).await.unwrap();
    b.evaluate(agent, tab, script()).await.unwrap();
    b.evaluate(agent, tab, script()).await.unwrap();
}

#[tokio::test]
async fn a_site_that_refuses_scripts_says_so() {
    let (b, _, agent, tab) = on_page().await;
    let _ = b.evaluate(agent, tab, script()).await;
    b.answer(tab, Answer::Deny).await.unwrap();
    assert!(matches!(
        b.evaluate(agent, tab, script()).await,
        Err(BrokerError::ScriptsRefused { .. })
    ));
}

#[tokio::test]
async fn approvals_off_lets_everything_through() {
    let engine = Recorder::default();
    engine.set_snapshot(Snapshot {
        nodes: vec![button("e1", "Send")],
        ..Snapshot::default()
    });
    let b = Broker::new()
        .with_backend(Arc::new(engine))
        .with_approvals(false);
    let agent = AgentId::new();
    let tab = b.open_tab(agent).await.unwrap();
    b.snapshot(agent, tab, SnapshotOptions::default())
        .await
        .unwrap();
    b.act(agent, tab, click("e1")).await.unwrap();
    b.evaluate(agent, tab, script()).await.unwrap();
}
