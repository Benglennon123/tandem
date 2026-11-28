//! End to end: raw JSON-RPC over an in-memory pipe into the MCP server and broker.

#![allow(clippy::unwrap_used)] // Helpers below are test-only but not `#[test]` fns.

use std::sync::Arc;

use rmcp::ServiceExt;
use serde_json::{Value, json};
use tandem_broker::Broker;
use tandem_engine_lite::LiteEngine;
use tandem_mcp::TandemServer;
use tandem_session::SessionStore;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

async fn send(w: &mut (impl AsyncWriteExt + Unpin), msg: Value) {
    let mut line = serde_json::to_vec(&msg).unwrap();
    line.push(b'\n');
    w.write_all(&line).await.unwrap();
}

async fn recv(r: &mut (impl AsyncBufReadExt + Unpin)) -> Value {
    let mut line = String::new();
    r.read_line(&mut line).await.unwrap();
    serde_json::from_str(&line).unwrap()
}

#[tokio::test]
async fn agent_can_open_tab_and_snapshot() {
    let sessions = Arc::new(SessionStore::new());
    let broker = Arc::new(
        Broker::new(Arc::clone(&sessions)).with_backend(Arc::new(LiteEngine::new(sessions))),
    );
    let (client, server_io) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        let running = TandemServer::new(broker).serve(server_io).await.unwrap();
        let _ = running.waiting().await;
    });

    let (rd, mut wr) = tokio::io::split(client);
    let mut rd = BufReader::new(rd);

    send(
        &mut wr,
        json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "0" }
            }
        }),
    )
    .await;
    let init = recv(&mut rd).await;
    assert!(
        init["result"]["capabilities"]["tools"].is_object(),
        "{init}"
    );
    assert_eq!(init["result"]["serverInfo"]["name"], "tandem");
    send(
        &mut wr,
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    )
    .await;

    send(
        &mut wr,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    )
    .await;
    let tools = recv(&mut rd).await;
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for expected in [
        "open_tab",
        "list_tabs",
        "navigate",
        "snapshot",
        "request_human",
        "click",
        "type_text",
        "hand_back",
        "escalate",
    ] {
        assert!(names.contains(&expected), "missing {expected} in {names:?}");
    }
    assert_eq!(names.contains(&"execute"), cfg!(feature = "code-mode"));

    send(
        &mut wr,
        json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "open_tab", "arguments": {} }
        }),
    )
    .await;
    let opened = recv(&mut rd).await;
    let text = opened["result"]["content"][0]["text"].as_str().unwrap();
    let tab = serde_json::from_str::<Value>(text).unwrap()["tab"].clone();

    send(
        &mut wr,
        json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "snapshot", "arguments": { "tab": tab } }
        }),
    )
    .await;
    let snap = recv(&mut rd).await;
    let text = snap["result"]["content"][0]["text"].as_str().unwrap();
    let tree: Value = serde_json::from_str(text).unwrap();
    assert_eq!(tree["root"]["role"], "document");
}

/// Starts a server, completes the MCP handshake and returns the client's two halves.
async fn connect() -> (
    BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>,
    tokio::io::WriteHalf<tokio::io::DuplexStream>,
) {
    let sessions = Arc::new(SessionStore::new());
    let broker = Arc::new(
        Broker::new(Arc::clone(&sessions)).with_backend(Arc::new(LiteEngine::new(sessions))),
    );
    let (client, server_io) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        let running = TandemServer::new(broker).serve(server_io).await.unwrap();
        let _ = running.waiting().await;
    });
    let (rd, mut wr) = tokio::io::split(client);
    let mut rd = BufReader::new(rd);
    send(
        &mut wr,
        json!({
            "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "0" }
            }
        }),
    )
    .await;
    recv(&mut rd).await;
    send(
        &mut wr,
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    )
    .await;
    (rd, wr)
}

/// Calls a tool and returns the raw JSON-RPC response.
async fn call(
    rd: &mut (impl AsyncBufReadExt + Unpin),
    wr: &mut (impl AsyncWriteExt + Unpin),
    id: u64,
    name: &str,
    arguments: Value,
) -> Value {
    send(
        wr,
        json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        }),
    )
    .await;
    recv(rd).await
}

fn body(resp: &Value) -> Value {
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    serde_json::from_str(text).unwrap()
}

#[tokio::test]
async fn click_without_cef_explains_why_and_hand_back_resumes() {
    let (mut rd, mut wr) = connect().await;

    let tab = body(&call(&mut rd, &mut wr, 1, "open_tab", json!({})).await)["tab"].clone();

    // The light engine cannot click yet and tandemd registers no CEF engine.
    let resp = call(
        &mut rd,
        &mut wr,
        2,
        "click",
        json!({ "tab": tab, "node_ref": 1 }),
    )
    .await;
    let msg = resp["error"]["message"].as_str().unwrap();
    assert!(msg.contains("no CEF engine is registered"), "{resp}");

    let resp = call(&mut rd, &mut wr, 3, "escalate", json!({ "tab": tab })).await;
    assert!(resp["error"].is_object(), "{resp}");

    call(
        &mut rd,
        &mut wr,
        4,
        "request_human",
        json!({ "tab": tab, "reason": "captcha" }),
    )
    .await;
    let tabs = body(&call(&mut rd, &mut wr, 5, "list_tabs", json!({})).await);
    assert_eq!(tabs[0]["control"]["state"], "awaiting_human", "{tabs}");
    assert_eq!(tabs[0]["engine"], "lite");

    let resp = call(
        &mut rd,
        &mut wr,
        6,
        "type_text",
        json!({ "tab": tab, "node_ref": 1, "text": "x" }),
    )
    .await;
    assert!(
        resp["error"]["message"]
            .as_str()
            .unwrap()
            .contains("paused"),
        "{resp}"
    );

    let resp = call(&mut rd, &mut wr, 7, "hand_back", json!({ "tab": tab })).await;
    assert_eq!(body(&resp)["ok"], true);
    let tabs = body(&call(&mut rd, &mut wr, 8, "list_tabs", json!({})).await);
    assert_eq!(tabs[0]["control"]["state"], "agent", "{tabs}");
}

#[tokio::test]
async fn agent_can_load_html_and_read_its_tree() {
    let (mut rd, mut wr) = connect().await;
    let opened = body(&call(&mut rd, &mut wr, 1, "open_tab", json!({})).await);
    let tab = opened["tab"].clone();

    let page = "data:text/html,<h1>Sign in</h1><form><input aria-label=Email>\
                <button>Continue</button></form>";
    let resp = call(
        &mut rd,
        &mut wr,
        2,
        "navigate",
        json!({ "tab": tab, "url": page }),
    )
    .await;
    assert!(resp["error"].is_null(), "{resp}");

    let tree = body(&call(&mut rd, &mut wr, 3, "snapshot", json!({ "tab": tab })).await);
    let root = &tree["root"];
    assert_eq!(root["children"][0]["role"], "heading", "{tree}");
    assert_eq!(root["children"][0]["name"], "Sign in");
    let form = &root["children"][1];
    assert_eq!(form["role"], "form");
    assert_eq!(form["children"][0]["name"], "Email");
    assert_eq!(form["children"][1]["role"], "button");
    assert_eq!(form["children"][1]["name"], "Continue");
}

#[cfg(feature = "code-mode")]
#[tokio::test]
async fn execute_runs_a_whole_task_and_returns_only_the_answer() {
    let (mut rd, mut wr) = connect().await;
    let code = r#"
        const tab = tandem.openTab();
        tandem.navigate(tab, 'data:text/html,<h1>Shop</h1><a href="/a">Cart</a><button>Buy now</button>');
        const tree = tandem.snapshot(tab);
        console.log('nodes', tandem.find(tree, {}).length);
        return tandem.find(tree, { role: 'button' }).map((n) => n.name);
    "#;
    let resp = call(&mut rd, &mut wr, 1, "execute", json!({ "code": code })).await;
    assert_eq!(resp["result"]["isError"], false, "{resp}");
    let out = body(&resp);
    assert_eq!(out["result"], json!(["Buy now"]));
    assert!(
        out["logs"][0].as_str().unwrap().starts_with("nodes "),
        "{out}"
    );

    // The tab it opened belongs to this agent, so plain tools see it too.
    let tabs = body(&call(&mut rd, &mut wr, 2, "list_tabs", json!({})).await);
    assert_eq!(tabs.as_array().unwrap().len(), 1);

    // Errors come back as a tool error the agent can read, with the logs so far.
    let code = "console.log('step 1'); tandem.snapshot('00000000-0000-0000-0000-000000000000');";
    let resp = call(&mut rd, &mut wr, 3, "execute", json!({ "code": code })).await;
    assert_eq!(resp["result"]["isError"], true, "{resp}");
    let out = body(&resp);
    assert!(
        out["error"].as_str().unwrap().contains("snapshot: "),
        "{out}"
    );
    assert_eq!(out["logs"], json!(["step 1"]));
}
