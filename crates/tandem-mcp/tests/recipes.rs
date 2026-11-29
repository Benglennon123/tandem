//! Recipes end to end: prove a task with `execute`, save it, approve it as the human,
//! run it with new inputs, and watch it stop with a diff when the page changed. Runs
//! only with code mode, since recipes are scripts.

#![cfg(feature = "code-mode")]
#![allow(clippy::unwrap_used)]

mod support;

use std::sync::Arc;

use rmcp::ServiceExt;
use serde_json::{Value, json};
use tandem_broker::Broker;
use tandem_core::{Action, Snapshot, SnapshotNode};
use tandem_mcp::TandemServer;
use tandem_recipes::RecipeStore;
use tandem_session::SessionStore;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

type Reader = BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>;
type Writer = tokio::io::WriteHalf<tokio::io::DuplexStream>;

struct Client {
    rd: Reader,
    wr: Writer,
    id: u64,
    actions: support::Actions,
}

impl Client {
    async fn connect(snapshot: Snapshot, store: Option<Arc<RecipeStore>>) -> Self {
        let engine = support::Scripted::new(snapshot);
        let actions = engine.actions();
        let mut broker = Broker::new(Arc::new(SessionStore::new())).with_backend(Arc::new(engine));
        if let Some(store) = store {
            broker = broker.with_recipes(store);
        }
        let (client, server_io) = tokio::io::duplex(256 * 1024);
        tokio::spawn(async move {
            let running = TandemServer::new(Arc::new(broker))
                .serve(server_io)
                .await
                .unwrap();
            let _ = running.waiting().await;
        });
        let (rd, wr) = tokio::io::split(client);
        let mut c = Self {
            rd: BufReader::new(rd),
            wr,
            id: 0,
            actions,
        };
        let init = c
            .rpc(
                "initialize",
                json!({
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "clientInfo": { "name": "test", "version": "0" }
                }),
            )
            .await;
        assert!(init["result"].is_object(), "{init}");
        c.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .await;
        c
    }

    async fn send(&mut self, msg: Value) {
        let mut line = serde_json::to_vec(&msg).unwrap();
        line.push(b'\n');
        self.wr.write_all(&line).await.unwrap();
    }

    async fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let id = self.id;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .await;
        let mut line = String::new();
        self.rd.read_line(&mut line).await.unwrap();
        serde_json::from_str(&line).unwrap()
    }

    /// Calls a tool. Returns whether it failed, and its text or error message as JSON
    /// when it parses, else as a string.
    async fn call(&mut self, name: &str, arguments: Value) -> (bool, Value) {
        let resp = self
            .rpc(
                "tools/call",
                json!({ "name": name, "arguments": arguments }),
            )
            .await;
        if let Some(message) = resp["error"]["message"].as_str() {
            return (true, json!(message));
        }
        let failed = resp["result"]["isError"] == true;
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        let body = serde_json::from_str(text).unwrap_or_else(|_| json!(text));
        (failed, body)
    }

    async fn tool_names(&mut self) -> Vec<String> {
        let tools = self.rpc("tools/list", json!({})).await;
        tools["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    }

    async fn tab_on(&mut self, url: &str) -> Value {
        let code = "const t = tandem.openTab(); tandem.navigate(t, params.url); return t;";
        let (failed, out) = self
            .call("execute", json!({ "code": code, "params": { "url": url } }))
            .await;
        assert!(!failed, "{out}");
        out["result"].clone()
    }
}

/// The sign-in page with its button renamed, as after a redesign.
fn redesigned() -> Snapshot {
    let mut page = support::sign_in();
    page.nodes[2] = SnapshotNode {
        node_ref: Some("e7".into()),
        role: "button".to_owned(),
        name: "Next".to_owned(),
        ..SnapshotNode::default()
    };
    page
}

const SCRIPT: &str = "
    const email = tandem.locate(tab, { role: 'textbox', name: 'Email' });
    tandem.typeText(tab, email.ref, params.email);
    tandem.click(tab, tandem.locate(tab, { role: 'button', name: 'continue' }).ref);
    return 'sent ' + params.email;
";

#[tokio::test]
async fn the_tools_exist_only_while_recipes_are_on() {
    let mut off = Client::connect(support::sign_in(), None).await;
    assert!(!off.tool_names().await.iter().any(|n| n.contains("recipe")));
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(RecipeStore::open(dir.path()));
    let mut on = Client::connect(support::sign_in(), Some(store)).await;
    let names = on.tool_names().await;
    for want in ["save_recipe", "list_recipes", "run_recipe"] {
        assert!(names.iter().any(|n| n == want), "{want}");
    }
}

#[tokio::test]
async fn a_proven_run_is_saved_approved_and_replayed_with_new_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(RecipeStore::open(dir.path()));
    let mut agent = Client::connect(support::sign_in(), Some(Arc::clone(&store))).await;
    let tab = agent.tab_on("https://example.com/login").await;

    let (failed, list) = agent.call("list_recipes", json!({ "tab": tab })).await;
    assert!(!failed);
    assert_eq!(list, json!([]));

    // The proving run.
    let (failed, out) = agent
        .call(
            "execute",
            json!({ "code": SCRIPT, "params": { "email": "a@b.c" }, "tab": tab }),
        )
        .await;
    assert!(!failed, "{out}");
    assert_eq!(out["result"], "sent a@b.c");

    let (failed, saved) = agent
        .call(
            "save_recipe",
            json!({ "name": "sign-up", "description": "Start a sign up with an email" }),
        )
        .await;
    assert!(!failed, "{saved}");
    assert_eq!(saved["site"], "https://example.com");
    assert_eq!(saved["targets"], 2);
    let recipe = store.get("https://example.com", "sign-up").unwrap();
    assert_eq!(recipe.starts_at, "/login");
    assert_eq!(recipe.params[0].name, "email");
    assert!(
        !serde_json::to_string(&recipe).unwrap().contains("a@b.c"),
        "input values are never kept"
    );

    // Nothing runs before the human approves it.
    let run = json!({ "name": "sign-up", "tab": tab, "params": { "email": "x@y.z" } });
    let (failed, err) = agent.call("run_recipe", run.clone()).await;
    assert!(failed);
    assert!(
        err.as_str().unwrap().contains("waits for the human"),
        "{err}"
    );

    store.approve("https://example.com", "sign-up", 1).unwrap();
    let (failed, out) = agent.call("run_recipe", run).await;
    assert!(!failed, "{out}");
    assert_eq!(out["result"], "sent x@y.z");
    assert_eq!(out["recipe"], "sign-up");
    assert!(
        agent
            .actions
            .lock()
            .unwrap()
            .iter()
            .any(|a| matches!(a, Action::Type { text, .. } if text == "x@y.z"))
    );

    let (failed, err) = agent
        .call(
            "run_recipe",
            json!({ "name": "sign-up", "tab": tab, "params": { "who": 1 } }),
        )
        .await;
    assert!(failed);
    assert!(err.as_str().unwrap().contains("missing `email`"), "{err}");

    let (_, list) = agent
        .call("list_recipes", json!({ "url": "https://example.com/x" }))
        .await;
    assert_eq!(list[0]["approved"], true);
    assert_eq!(list[0]["runs"], 1);

    // After a redesign the button is gone: the run stops and says what changed.
    let mut later = Client::connect(redesigned(), Some(Arc::clone(&store))).await;
    let tab = later.tab_on("https://example.com/login").await;
    let (failed, out) = later
        .call(
            "run_recipe",
            json!({ "name": "sign-up", "tab": tab, "params": { "email": "x@y.z" } }),
        )
        .await;
    assert!(failed, "{out}");
    let error = out["stopped"]["error"].as_str().unwrap();
    assert!(
        error.contains("target gone: no button \"continue\""),
        "{error}"
    );
    assert!(
        error.contains("When saved it was: button \"Continue\" [e3]"),
        "{error}"
    );
    assert!(
        error.contains("Now on the page: button \"Next\" [e7]"),
        "{error}"
    );
    assert_eq!(out["stopped"]["url"], "https://example.com/login");
    assert_eq!(
        store
            .get("https://example.com", "sign-up")
            .unwrap()
            .stats
            .passed,
        1
    );
}

#[tokio::test]
async fn saves_refuse_refs_and_secret_fields_and_runs_stay_on_their_site() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(RecipeStore::open(dir.path()));
    let mut agent = Client::connect(support::sign_in(), Some(Arc::clone(&store))).await;
    let (failed, err) = agent
        .call("save_recipe", json!({ "name": "x", "description": "d" }))
        .await;
    assert!(failed);
    assert!(err.as_str().unwrap().contains("execute first"), "{err}");
    let tab = agent.tab_on("https://example.com/login").await;

    let code = "tandem.click(tab, 'e3'); return 1;";
    let (failed, _) = agent
        .call("execute", json!({ "code": code, "tab": tab }))
        .await;
    assert!(!failed);
    let (failed, err) = agent
        .call("save_recipe", json!({ "name": "x", "description": "d" }))
        .await;
    assert!(failed);
    assert!(err.as_str().unwrap().contains("ref 'e3'"), "{err}");

    // A run that typed into a secret field cannot be kept.
    let mut page = support::sign_in();
    page.nodes[1].name = "Password".to_owned();
    let mut secret = Client::connect(page, Some(Arc::clone(&store))).await;
    let stab = secret.tab_on("https://example.com/login").await;
    let code = "const f = tandem.locate(tab, { role: 'textbox', name: 'Password' });
                tandem.typeText(tab, f.ref, params.word); return 1;";
    let (failed, _) = secret
        .call(
            "execute",
            json!({ "code": code, "tab": stab, "params": { "word": "x" } }),
        )
        .await;
    assert!(!failed);
    let (failed, err) = secret
        .call(
            "save_recipe",
            json!({ "name": "login", "description": "d" }),
        )
        .await;
    assert!(failed);
    assert!(err.as_str().unwrap().contains("never sign in"), "{err}");

    // A recipe may not leave its site.
    let code = "tandem.navigate(tab, 'https://evil.example.net/'); return 1;";
    let (failed, _) = agent
        .call("execute", json!({ "code": code, "tab": tab }))
        .await;
    assert!(!failed, "a plain execute may go anywhere");
    let (failed, _) = agent
        .call("save_recipe", json!({ "name": "away", "description": "d" }))
        .await;
    assert!(!failed);
    store.approve_all(1).unwrap();
    let back = "tandem.navigate(tab, 'https://example.com/login');";
    agent
        .call("execute", json!({ "code": back, "tab": tab }))
        .await;
    let (failed, out) = agent
        .call("run_recipe", json!({ "name": "away", "tab": tab }))
        .await;
    assert!(failed);
    assert!(
        out["stopped"]["error"]
            .as_str()
            .unwrap_or_else(|| panic!("{out}"))
            .contains("stays on https://example.com"),
        "{out}"
    );
}
