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

#[tokio::test]
async fn clicks_take_a_point_and_dialogs_an_answer() {
    let (broker, actions) = support::broker(support::sign_in());
    let agent = AgentId::new();
    let tab = dispatch(&broker, agent, "openTab", &[]).await.unwrap();
    let point = [
        tab.clone(),
        json!({ "x": 120.4, "y": 80 }),
        json!({ "count": 2 }),
    ];
    dispatch(&broker, agent, "click", &point).await.unwrap();
    assert!(matches!(
        actions.lock().unwrap().last(),
        Some(Action::ClickAt {
            x: 120,
            y: 80,
            count: 2,
            ..
        })
    ));
    let answer = [tab.clone(), json!(true), json!("Vega")];
    dispatch(&broker, agent, "handleDialog", &answer)
        .await
        .unwrap();
    assert_eq!(
        actions.lock().unwrap().last(),
        Some(&Action::HandleDialog {
            accept: true,
            text: Some("Vega".to_owned())
        })
    );
    let err = dispatch(&broker, agent, "click", &[tab, json!({ "x": 1 })])
        .await
        .unwrap_err();
    assert_eq!(err, "click: bad point: give x and y");
}

#[tokio::test]
async fn screenshots_come_back_as_base64() {
    let (broker, _) = support::broker(support::sign_in());
    let agent = AgentId::new();
    let tab = dispatch(&broker, agent, "openTab", &[]).await.unwrap();
    let shot = dispatch(&broker, agent, "screenshot", &[tab])
        .await
        .unwrap();
    assert_eq!(shot["base64"], "/9g=");
    assert_eq!(shot["mime"], "image/jpeg");
}

#[tokio::test]
async fn page_scripts_run_with_their_arguments() {
    let (broker, _) = support::broker(support::sign_in());
    let agent = AgentId::new();
    let tab = dispatch(&broker, agent, "openTab", &[]).await.unwrap();
    let script = json!({ "function": "(n) => n + 1" });
    let args = [tab.clone(), script, json!([41])];
    // The human allows scripts on the site the first time.
    let ask = dispatch(&broker, agent, "evaluate", &args)
        .await
        .unwrap_err();
    assert!(ask.contains("waits for the human to approve"), "{ask}");
    let tabs = dispatch(&broker, agent, "listTabs", &[]).await.unwrap();
    assert_eq!(tabs[0]["control"]["state"], "awaiting_approval", "{tabs}");
    let id: tandem_core::TabId = serde_json::from_value(tab.clone()).unwrap();
    broker
        .answer(id, tandem_core::Answer::Always)
        .await
        .unwrap();
    let tabs = dispatch(&broker, agent, "listTabs", &[]).await.unwrap();
    assert!(
        tabs[0]["note"].as_str().unwrap().contains("allowed"),
        "{tabs}"
    );
    let answer = dispatch(&broker, agent, "evaluate", &args).await.unwrap();
    // The broker runs its trail watcher first, in the same call. See ADR 0041.
    let ran = answer["ran"].as_str().unwrap();
    assert!(ran.ends_with("\n((n) => n + 1)(...[41])"), "{answer}");
    let bad = [tab.clone(), json!({ "expression": "1" }), json!([2])];
    let err = dispatch(&broker, agent, "evaluate", &bad)
        .await
        .unwrap_err();
    assert_eq!(err, "evaluate: arguments need a function, not a string");
    let other = dispatch(&broker, AgentId::new(), "evaluate", &args).await;
    assert!(other.is_err(), "another agent's tab");
}

#[tokio::test]
async fn a_request_for_the_human_pauses_the_tab_until_hand_back() {
    let (broker, actions) = support::broker(support::sign_in());
    let agent = AgentId::new();
    let tab = dispatch(&broker, agent, "openTab", &[]).await.unwrap();
    let click = [tab.clone(), json!("e3"), json!({ "count": 2 })];
    let result = dispatch(&broker, agent, "click", &click).await.unwrap();
    assert_eq!(result["title"], "Page", "{result}");
    assert!(matches!(
        &actions.lock().unwrap()[0],
        Action::Click { target, count: 2, .. } if target.as_str() == "e3"
    ));

    let ask = [tab.clone(), json!("captcha")];
    dispatch(&broker, agent, "requestHuman", &ask)
        .await
        .unwrap();
    let tabs = dispatch(&broker, agent, "listTabs", &[]).await.unwrap();
    assert_eq!(tabs[0]["control"]["state"], "awaiting_human", "{tabs}");
    let typed = [tab.clone(), json!("e2"), json!("x")];
    let err = dispatch(&broker, agent, "typeText", &typed)
        .await
        .unwrap_err();
    assert!(err.contains("paused"), "{err}");

    dispatch(&broker, agent, "handBack", std::slice::from_ref(&tab))
        .await
        .unwrap();
    let tabs = dispatch(&broker, agent, "listTabs", &[]).await.unwrap();
    assert_eq!(tabs[0]["control"]["state"], "agent", "{tabs}");
}

#[tokio::test]
async fn navigate_takes_a_relative_url_or_one_history_step() {
    let (broker, _) = support::broker(support::sign_in());
    let agent = AgentId::new();
    let tab = dispatch(&broker, agent, "openTab", &[]).await.unwrap();
    let go = |target: serde_json::Value| [tab.clone(), target];
    let page = "http://127.0.0.1:9/r/x/shop/search?category=mugs";
    dispatch(&broker, agent, "navigate", &go(json!(page)))
        .await
        .unwrap();
    let next = dispatch(
        &broker,
        agent,
        "navigate",
        &go(json!("?category=mugs&page=2")),
    )
    .await
    .unwrap();
    assert_eq!(
        next["url"],
        "http://127.0.0.1:9/r/x/shop/search?category=mugs&page=2"
    );
    let item = dispatch(
        &broker,
        agent,
        "navigate",
        &go(json!("/r/x/shop/item/mug-258")),
    )
    .await
    .unwrap();
    assert_eq!(item["url"], "http://127.0.0.1:9/r/x/shop/item/mug-258");

    let both = json!({ "url": page, "to": "back" });
    let err = dispatch(&broker, agent, "navigate", &go(both))
        .await
        .unwrap_err();
    assert!(err.starts_with("navigate: "), "{err}");
}

#[tokio::test]
async fn a_tab_left_out_is_the_current_one() {
    use tandem_mcp::code::target::fill_tab;
    let (broker, _) = support::broker(support::sign_in());
    let agent = AgentId::new();
    let mut args = vec![json!(null), json!("e1")];
    let err = fill_tab(&broker, agent, "click", &mut args)
        .await
        .unwrap_err();
    assert!(err.contains("no tab yet"), "{err}");

    // A first navigate opens one.
    let mut args = vec![json!(null), json!("https://example.com/")];
    fill_tab(&broker, agent, "navigate", &mut args)
        .await
        .unwrap();
    let opened = broker.current_tab(agent).unwrap();
    assert_eq!(args[0], json!(opened));

    let mut args = vec![];
    fill_tab(&broker, agent, "snapshot", &mut args)
        .await
        .unwrap();
    assert_eq!(args, vec![json!(opened)]);

    // A tab given is used and becomes current.
    let second = dispatch(&broker, agent, "openTab", &[]).await.unwrap();
    let mut args = vec![json!(opened)];
    fill_tab(&broker, agent, "snapshot", &mut args)
        .await
        .unwrap();
    assert_eq!(
        broker.current_tab(agent),
        Some(serde_json::from_value(json!(opened)).unwrap())
    );
    assert_ne!(json!(opened), second);

    let mut args = vec![];
    fill_tab(&broker, agent, "listTabs", &mut args)
        .await
        .unwrap();
    assert!(args.is_empty());
}

#[tokio::test]
async fn logs_take_their_options_and_come_back_as_lines() {
    let (broker, _) = support::broker(support::sign_in());
    let agent = AgentId::new();
    let tab = dispatch(&broker, agent, "openTab", &[]).await.unwrap();
    let options = json!({ "since": "last", "match": "api", "all": true, "limit": 5 });
    let log = dispatch(&broker, agent, "logs", &[tab.clone(), options])
        .await
        .unwrap();
    let query = log["console"][0].as_str().unwrap();
    assert!(
        query.contains("all: true") && query.contains("Last"),
        "{query}"
    );
    assert_eq!(log["network"][0], "404 GET /api/user (fetch, 12 ms)");
    assert!(log.get("note").is_none(), "{log}");
    let err = dispatch(
        &broker,
        agent,
        "logs",
        &[tab.clone(), json!({ "since": "never" })],
    )
    .await
    .unwrap_err();
    assert!(err.starts_with("logs: bad options"), "{err}");
    let other = dispatch(&broker, AgentId::new(), "logs", &[tab]).await;
    assert!(other.is_err());
}
