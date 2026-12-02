//! Code mode's tailor ops: an agent tries a tailor, hands it to the human, and reads a
//! page's tailors. Runs without V8: it calls the op mapping directly.

#![allow(clippy::unwrap_used)]

mod support;

use std::sync::Arc;

use serde_json::json;
use tandem_broker::Broker;
use tandem_core::AgentId;
use tandem_mcp::code::api::dispatch;
use tandem_tailors::TailorStore;

fn broker(dir: &std::path::Path) -> (Arc<Broker>, Arc<TailorStore>) {
    let store = Arc::new(TailorStore::open(dir));
    let broker = Broker::new()
        .with_backend(Arc::new(support::Scripted::new(support::sign_in())))
        .with_approvals(false)
        .with_tailors(Arc::clone(&store));
    (Arc::new(broker), store)
}

#[tokio::test]
async fn an_agent_tries_proposes_and_lists_a_tailor() {
    let dir = tempfile::tempdir().unwrap();
    let (broker, store) = broker(dir.path());
    let agent = AgentId::new();
    let tab = dispatch(&broker, agent, "openTab", &[]).await.unwrap();
    let url = json!("https://www.youtube.com/");
    dispatch(&broker, agent, "navigate", &[tab.clone(), url])
        .await
        .unwrap();

    let draft = json!({ "css": "ytd-reel-shelf-renderer { display: none }" });
    let errors = dispatch(&broker, agent, "previewTailor", &[tab.clone(), draft])
        .await
        .unwrap();
    assert_eq!(errors, json!([]));
    let throws = json!({ "js": "throw new Error('x')" });
    let errors = dispatch(&broker, agent, "previewTailor", &[tab.clone(), throws])
        .await
        .unwrap();
    assert_eq!(errors, json!(["preview: Error: thrown"]));

    let proposal = json!({
        "name": "Hide Shorts",
        "css": "ytd-reel-shelf-renderer { display: none }",
        "js": "fetch('https://x.io')",
    });
    let made = dispatch(&broker, agent, "proposeTailor", &[tab.clone(), proposal])
        .await
        .unwrap();
    assert_eq!(made["flags"], json!(["js line 1: sends data to a server"]));
    assert!(
        store.active_set().tailors.is_empty(),
        "nothing runs unreviewed"
    );

    let listed = dispatch(&broker, agent, "listTailors", &[tab.clone(), json!(null)])
        .await
        .unwrap();
    assert_eq!(listed[0]["name"], "Hide Shorts");
    assert_eq!(listed[0]["sites"], json!(["www.youtube.com"]));
    assert_eq!(listed[0]["waiting"], true);
    assert_eq!(listed[0]["on"], false);
    let elsewhere = dispatch(
        &broker,
        agent,
        "listTailors",
        &[tab, json!("https://a.com/")],
    )
    .await
    .unwrap();
    assert_eq!(elsewhere, json!([]));
}

#[tokio::test]
async fn a_proposal_needs_a_name() {
    let dir = tempfile::tempdir().unwrap();
    let (broker, _) = broker(dir.path());
    let agent = AgentId::new();
    let tab = dispatch(&broker, agent, "openTab", &[]).await.unwrap();
    dispatch(
        &broker,
        agent,
        "navigate",
        &[tab.clone(), json!("https://a.com/")],
    )
    .await
    .unwrap();
    let err = dispatch(
        &broker,
        agent,
        "proposeTailor",
        &[tab, json!({ "css": "a{}" })],
    )
    .await
    .unwrap_err();
    assert!(err.starts_with("proposeTailor: bad tailor"), "{err}");
}
