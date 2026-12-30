//! An agent that reconnects over the socket finds the tab its last connection left,
//! and takes it up again instead of opening another.

#![cfg(feature = "code-mode")]
#![allow(clippy::unwrap_used)] // Helpers below are test-only but not `#[test]` fns.

mod support;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tandem_broker::Broker;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

/// Runs each script in `codes` on one new connection from the app `client`, then
/// disconnects and waits until the broker let its tabs go.
async fn connection(path: &Path, broker: &Broker, client: &str, codes: &[&str]) -> Vec<Value> {
    let (rd, mut wr) = UnixStream::connect(path).await.unwrap().into_split();
    let mut lines = BufReader::new(rd).lines();
    let hello = json!({
        "jsonrpc": "2.0", "id": 0, "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": client, "version": "0" }
        }
    });
    wr.write_all(format!("{hello}\n").as_bytes()).await.unwrap();
    lines.next_line().await.unwrap().unwrap();
    let ready = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    wr.write_all(format!("{ready}\n").as_bytes()).await.unwrap();

    let mut out = Vec::new();
    for code in codes {
        let call = json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "execute", "arguments": { "code": code } }
        });
        wr.write_all(format!("{call}\n").as_bytes()).await.unwrap();
        let line = lines.next_line().await.unwrap().unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        out.push(serde_json::from_str(text).unwrap());
    }
    drop((lines, wr));
    for _ in 0..200 {
        if broker.all_tabs().is_empty() {
            return out;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the broker still holds tabs of a closed connection");
}

#[tokio::test]
async fn a_second_connection_finds_and_takes_the_first_ones_tab() {
    let (broker, _) = support::with_approvals(support::sign_in(), false);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tandem.sock");
    let server = tokio::spawn({
        let (path, broker) = (path.clone(), Arc::clone(&broker));
        async move { tandem_mcp::serve_unix(&path, broker).await }
    });
    while !path.exists() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let open =
        "const t = tandem.openTab(); tandem.navigate(t, 'https://example.com/form'); return t";
    let first = connection(&path, &broker, "claude", &[open]).await;
    let tab = &first[0]["result"];
    assert!(first[0].get("left_tabs").is_none(), "{first:?}");

    // Its own list is still an empty array. The result points at the tab.
    let list = "return tandem.listTabs()";
    let second = connection(&path, &broker, "claude", &[list]).await;
    assert_eq!(second[0]["result"], json!([]));
    let note = second[0]["left_tabs"].as_str().unwrap();
    assert!(note.starts_with("1 open"), "{note}");
    assert!(note.contains("listHumanTabs()"), "{note}");

    // An agent of another app hears nothing of it.
    let find = "return tandem.listHumanTabs()";
    let other = connection(&path, &broker, "codex", &[find]).await;
    assert_eq!(other[0], json!({ "result": [] }));

    let take = "const { id } = tandem.listHumanTabs().find((t) => t.left); tandem.takeTab(id); \
                return tandem.listTabs().map((t) => t.id)";
    let third = connection(&path, &broker, "claude", &[take, list]).await;
    assert_eq!(third[0], json!({ "result": [tab] }));
    assert!(third[1].get("left_tabs").is_none(), "{third:?}");
    server.abort();
}
