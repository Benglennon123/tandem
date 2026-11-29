//! Code mode's ops drive the broker as the calling agent, with the same checks as the
//! tools. Runs without V8: it calls the op mapping directly.

#![allow(clippy::unwrap_used)]

mod support;

use serde_json::json;
use tandem_core::{Action, AgentId};
use tandem_mcp::code::api::dispatch;

#[tokio::test]
async fn ops_drive_the_broker_as_the_agent() {
    let (broker, actions) = support::broker(support::sign_in());
    let agent = AgentId::new();
    let tab = dispatch(&broker, agent, "openTab", &[]).await.unwrap();
    let url = json!("https://example.com/");
    let result = dispatch(&broker, agent, "navigate", &[tab.clone(), url])
        .await
        .unwrap();
    assert_eq!(result["url"], "https://example.com/");
    let snapshot = dispatch(&broker, agent, "snapshot", std::slice::from_ref(&tab))
        .await
        .unwrap();
    assert_eq!(snapshot["nodes"][2]["ref"], "e3", "{snapshot}");
    let tabs = dispatch(&broker, agent, "listTabs", &[]).await.unwrap();
    assert_eq!(tabs[0]["id"], tab);

    let args = [
        tab.clone(),
        json!("e2"),
        json!("a@b.c"),
        json!({ "submit": true }),
    ];
    dispatch(&broker, agent, "typeText", &args).await.unwrap();
    assert!(matches!(
        actions.lock().unwrap().last(),
        Some(Action::Type { submit: true, .. })
    ));

    // Another agent cannot touch it.
    let other = dispatch(&broker, AgentId::new(), "snapshot", &[tab])
        .await
        .unwrap_err();
    assert!(other.starts_with("snapshot: "), "{other}");
}

#[tokio::test]
async fn bad_arguments_say_which_one() {
    let (broker, _) = support::broker(support::sign_in());
    let agent = AgentId::new();
    let err = dispatch(&broker, agent, "navigate", &[json!(5)])
        .await
        .unwrap_err();
    assert!(err.starts_with("navigate: bad "), "{err}");
    let err = dispatch(&broker, agent, "nope", &[]).await.unwrap_err();
    assert_eq!(err, "unknown op `nope`");
}
