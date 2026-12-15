//! End to end: raw JSON-RPC over an in-memory pipe into the MCP server and broker,
//! with a scripted engine behind it.

#![allow(clippy::unwrap_used)] // Helpers below are test-only but not `#[test]` fns.

mod support;

use rmcp::ServiceExt;
use serde_json::{Value, json};
use tandem_mcp::TandemServer;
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
async fn agents_get_only_execute_and_screenshot() {
    let (broker, _) = support::broker(support::sign_in());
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
    let want: &[&str] = if cfg!(feature = "code-mode") {
        &["execute", "screenshot"]
    } else {
        &["screenshot"]
    };
    let mut names = names;
    names.sort_unstable();
    assert_eq!(names, want);

    let instructions = init["result"]["instructions"].as_str().unwrap();
    assert!(instructions.contains("execute"), "{instructions}");
    assert!(!instructions.contains("recipe"), "{instructions}");
}

#[cfg(feature = "code-mode")]
/// Starts a server, completes the MCP handshake and returns the client's two halves.
async fn connect() -> (
    BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>,
    tokio::io::WriteHalf<tokio::io::DuplexStream>,
) {
    // These tests are of the plumbing. Approvals have their own in `code_api`.
    let (broker, _) = support::with_approvals(support::sign_in(), false);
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

#[cfg(feature = "code-mode")]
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

#[cfg(feature = "code-mode")]
fn body(resp: &Value) -> Value {
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    serde_json::from_str(text).unwrap()
}

#[cfg(feature = "code-mode")]
#[tokio::test]
async fn execute_runs_a_whole_task_and_returns_only_the_answer() {
    let (mut rd, mut wr) = connect().await;
    let code = r#"
        const tab = tandem.openTab();
        tandem.navigate(tab, 'https://example.com/shop');
        const tree = tandem.snapshot(tab);
        console.log('nodes', tandem.find(tree, {}).length);
        return tandem.find(tree, { role: 'button' }).map((n) => n.name);
    "#;
    let resp = call(&mut rd, &mut wr, 1, "execute", json!({ "code": code })).await;
    assert_eq!(resp["result"]["isError"], false, "{resp}");
    let out = body(&resp);
    assert_eq!(out["result"], json!(["Continue"]));
    assert!(
        out["logs"][0].as_str().unwrap().starts_with("nodes "),
        "{out}"
    );

    // A snapshot returned whole is its text. Its nodes stay for code.
    let code = r#"
        const tab = tandem.listTabs()[0].id;
        const tree = tandem.snapshot(tab);
        return { tree, nodes: tree.nodes.length > 0 };
    "#;
    let out = body(&call(&mut rd, &mut wr, 11, "execute", json!({ "code": code })).await);
    let keys: Vec<&String> = out["result"]["tree"].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["text", "truncated"], "{out}");
    assert_eq!(out["result"]["nodes"], true, "{out}");

    // A function goes to the page as its source, with its arguments.
    let code = r#"
        const tab = tandem.listTabs()[0].id;
        return [tandem.evaluate(tab, (a, b) => a + b, 1, 2), tandem.evaluate(tab, 'document.title')];
    "#;
    let out = body(&call(&mut rd, &mut wr, 10, "execute", json!({ "code": code })).await);
    // The broker runs its trail watcher first, in the same call.
    let ran = |i: usize| {
        out["result"][i]["ran"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    assert!(ran(0).ends_with("\n((a, b) => a + b)(...[1,2])"), "{out}");
    assert!(ran(1).ends_with("\ndocument.title"), "{out}");

    // The tab it opened lives on for the next run, and screenshot can see it.
    let code = "return tandem.listTabs().map((t) => t.id);";
    let tabs = body(&call(&mut rd, &mut wr, 2, "execute", json!({ "code": code })).await);
    let tab = tabs["result"][0].clone();
    assert!(tab.is_string(), "{tabs}");
    let shot = call(&mut rd, &mut wr, 4, "screenshot", json!({ "tab": tab })).await;
    assert_eq!(shot["result"]["content"][0]["type"], "image", "{shot}");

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

#[cfg(feature = "code-mode")]
#[tokio::test]
async fn execute_waits_for_the_humans_answer_before_it_returns() {
    let (broker, _) = support::broker(support::sign_in());
    let served = std::sync::Arc::clone(&broker);
    let (client, server_io) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        let running = TandemServer::new(served).serve(server_io).await.unwrap();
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

    // The human answers a moment after the agent's script asks.
    let human = std::sync::Arc::clone(&broker);
    tokio::spawn(async move {
        loop {
            let waiting: Vec<_> = human
                .all_tabs()
                .into_iter()
                .filter(|t| matches!(t.control, tandem_core::Control::AwaitingApproval { .. }))
                .map(|t| t.id)
                .collect();
            if let Some(&tab) = waiting.first() {
                human.answer(tab, tandem_core::Answer::Once).await.unwrap();
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    });
    let code = r"
        const tab = tandem.openTab();
        return tandem.evaluate(tab, 'document.title');
    ";
    let resp = call(&mut rd, &mut wr, 1, "execute", json!({ "code": code })).await;
    let out = body(&resp);
    assert!(
        out["error"]
            .as_str()
            .unwrap()
            .contains("waits for the human to approve"),
        "{out}"
    );
    let answered = out["approval"]["answered"][0].as_str().unwrap();
    assert!(answered.contains("allowed one script"), "{out}");
    assert!(out["approval"].get("still_waiting").is_none(), "{out}");
}

#[cfg(feature = "code-mode")]
#[tokio::test]
async fn an_ask_from_an_earlier_call_does_not_stall_the_next() {
    let (broker, _) = support::broker(support::sign_in());
    let server = TandemServer::new(std::sync::Arc::clone(&broker));
    // An earlier call asked to run a script and waited its limit unanswered.
    let tab = broker.open_tab(server.agent()).await.unwrap();
    let script = tandem_core::Evaluate::new(
        tandem_core::Script::Expression("document.title".into()),
        vec![],
    )
    .unwrap();
    assert!(broker.evaluate(server.agent(), tab, script).await.is_err());
    let (client, server_io) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        let running = server.serve(server_io).await.unwrap();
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

    // A call that asks nothing returns at once, and says what still waits.
    let code = "return tandem.listTabs().length;";
    let resp = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        call(&mut rd, &mut wr, 1, "execute", json!({ "code": code })),
    )
    .await
    .expect("the call waited on the earlier ask");
    let out = body(&resp);
    assert_eq!(out["result"], 1, "{out}");
    assert_eq!(
        out["approval"]["still_waiting"][0], "run a script on this page",
        "{out}"
    );
}
