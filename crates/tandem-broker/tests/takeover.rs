//! End to end: the human takes over an agent's tab, every agent call pauses, and the
//! agent carries on once the human hands back.

#![allow(clippy::unwrap_used)] // Helpers below are test-only but not `#[test]` fns.

use std::sync::Arc;

use tandem_broker::{Broker, BrokerError};
use tandem_core::{AgentId, Control, EngineKind, TabId};
use tandem_engine_lite::LiteEngine;
use tandem_session::SessionStore;
use url::Url;

fn broker() -> Broker {
    let sessions = Arc::new(SessionStore::new());
    Broker::new(Arc::clone(&sessions)).with_backend(Arc::new(LiteEngine::new(sessions)))
}

fn page(body: &str) -> Url {
    Url::parse(&format!("data:text/html,<html><body>{body}</body></html>")).unwrap()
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
    let tab = b.open_tab(agent, EngineKind::Lite).await.unwrap();
    b.navigate(agent, tab, page("<p>step one</p>"))
        .await
        .unwrap();
    assert!(b.snapshot(agent, tab).await.is_ok());
    let logged = b.log().for_agent(agent).len();

    // The shell saw the human click in the page.
    b.human_takeover(tab).unwrap();
    assert_eq!(control(&b, tab), Control::Human);

    // Every agent call is refused while the human drives.
    assert!(is_paused(b.snapshot(agent, tab).await, tab));
    assert!(is_paused(
        b.navigate(agent, tab, page("<p>elsewhere</p>")).await,
        tab
    ));
    assert!(is_paused(b.click(agent, tab, 1).await, tab));
    assert!(is_paused(b.type_text(agent, tab, 1, "x").await, tab));
    assert!(is_paused(b.request_human(agent, tab, "help"), tab));
    assert!(is_paused(
        b.escalate(agent, tab, EngineKind::Cef).await,
        tab
    ));
    // The agent cannot hand the tab back to itself.
    assert!(is_paused(b.agent_hand_back(agent, tab), tab));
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
    b.navigate(agent, tab, page("<p>step two</p>"))
        .await
        .unwrap();
    assert!(b.snapshot(agent, tab).await.is_ok());
}

#[tokio::test]
async fn human_input_during_a_handoff_becomes_a_takeover() {
    let b = broker();
    let agent = AgentId::new();
    let tab = b.open_tab(agent, EngineKind::Lite).await.unwrap();

    b.request_human(agent, tab, "captcha").unwrap();
    b.human_takeover(tab).unwrap();
    assert_eq!(control(&b, tab), Control::Human);

    // The agent could undo its own request, but not a takeover.
    assert!(is_paused(b.agent_hand_back(agent, tab), tab));

    b.hand_back(tab).unwrap();
    assert!(b.snapshot(agent, tab).await.is_ok());
}

#[tokio::test]
async fn takeover_of_an_unknown_tab_fails() {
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
    let taken = b.open_tab(alice, EngineKind::Lite).await.unwrap();
    let free = b.open_tab(bob, EngineKind::Lite).await.unwrap();

    b.human_takeover(taken).unwrap();
    assert!(is_paused(b.snapshot(alice, taken).await, taken));
    assert!(b.snapshot(bob, free).await.is_ok());
    assert_eq!(control(&b, free), Control::Agent);
}
