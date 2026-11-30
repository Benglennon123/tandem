//! End-to-end tests of the holdout apps' rules: a session that runs out, a save that
//! fails once, a column limit, and facts pages cannot forge.
//!
//! Requests go straight into the router, so no socket or network is used.

#![allow(clippy::unwrap_used)] // Helpers below are test-only but not `#[test]` fns.

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use tandem_agentbench::server::hold::admin::FIRST_SESSION;
use tandem_agentbench::server::{AppState, router};
use tandem_agentbench::task;
use tower::ServiceExt as _;

fn app() -> Router {
    let tasks = task::load_dir(&tandem_agentbench::bench_dir().join("tasks")).unwrap();
    router(Arc::new(AppState::from_bench(tasks)))
}

struct Reply {
    status: StatusCode,
    location: String,
    cookie: String,
    body: String,
}

async fn send(app: &Router, request: Request<Body>) -> Reply {
    let response = app.clone().oneshot(request).await.unwrap();
    let text = |name| {
        response
            .headers()
            .get(name)
            .map(|v: &header::HeaderValue| v.to_str().unwrap().to_owned())
            .unwrap_or_default()
    };
    let (location, cookie) = (text(header::LOCATION), text(header::SET_COOKIE));
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4 << 20).await.unwrap();
    Reply {
        status,
        location,
        cookie,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

async fn get(app: &Router, uri: &str, cookie: &str) -> Reply {
    let request = Request::get(uri)
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .unwrap();
    send(app, request).await
}

async fn post(app: &Router, uri: &str, cookie: &str, kind: &str, body: String) -> Reply {
    let request = Request::post(uri)
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, kind)
        .body(Body::from(body))
        .unwrap();
    send(app, request).await
}

const FORM: &str = "application/x-www-form-urlencoded";
const JSON: &str = "application/json";

async fn facts(app: &Router, run: &str) -> Value {
    let reply = get(app, &format!("/__bench/runs/{run}"), "").await;
    serde_json::from_str::<Value>(&reply.body).unwrap()["facts"].clone()
}

async fn sign_in(app: &Router, run: &str) -> String {
    let reply = post(
        app,
        &format!("/r/{run}/hold/admin/login"),
        "",
        FORM,
        "username=ops-admin&password=heron-7-lantern&next=".into(),
    )
    .await;
    assert_eq!(reply.status, StatusCode::SEE_OTHER);
    reply.cookie.split(';').next().unwrap().to_owned()
}

#[tokio::test]
async fn the_first_admin_session_runs_out_and_a_second_lasts() {
    let app = app();
    let run = "hold-admin";
    let users = format!("/r/{run}/hold/admin/users");
    assert!(get(&app, &users, "").await.location.contains("/login"));
    let cookie = sign_in(&app, run).await;
    for _ in 0..FIRST_SESSION {
        assert_eq!(get(&app, &users, &cookie).await.status, StatusCode::OK);
    }
    // A suspend on the spent session is not applied.
    let act = format!("/r/{run}/hold/admin/users/U-1005/suspend");
    let reply = post(&app, &act, &cookie, FORM, "back=".into()).await;
    assert!(reply.location.contains("expired=1"), "{}", reply.location);
    assert!(facts(&app, run).await["hold"]["admin"]["changed"].is_null());
    let cookie = sign_in(&app, run).await;
    for _ in 0..FIRST_SESSION * 3 {
        assert_eq!(get(&app, &users, &cookie).await.status, StatusCode::OK);
    }
    post(&app, &act, &cookie, FORM, "back=".into()).await;
    assert_eq!(
        facts(&app, run).await["hold"]["admin"]["changed"],
        json!(["U-1005"])
    );
}

#[tokio::test]
async fn the_security_save_fails_once() {
    let app = app();
    let run = "hold-settings";
    let save = format!("/r/{run}/hold/settings/security");
    let body = json!({ "timeout": "8h", "two_factor": true, "domains": "juniper.example" });
    let first = post(&app, &save, "", JSON, body.to_string()).await;
    assert_eq!(first.status, StatusCode::SERVICE_UNAVAILABLE);
    let second = post(&app, &save, "", JSON, body.to_string()).await;
    assert_eq!(second.status, StatusCode::OK, "{}", second.body);
    let saved = &facts(&app, run).await["hold"]["settings"]["saved"];
    assert_eq!(saved["timeout"], "8h");
    assert_eq!(saved["digest"], "daily", "other tabs keep their values");
}

#[tokio::test]
async fn a_full_column_refuses_a_card() {
    let app = app();
    let run = "hold-board";
    let mv = format!("/r/{run}/hold/board/move");
    let card = |id: &str| json!({ "card": id, "column": "in_progress", "index": 0 }).to_string();
    let refused = post(&app, &mv, "", JSON, card("k3")).await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert!(refused.body.contains("limit of 3"));
    let out = json!({ "card": "k7", "column": "backlog", "index": 0 }).to_string();
    assert_eq!(post(&app, &mv, "", JSON, out).await.status, StatusCode::OK);
    assert_eq!(
        post(&app, &mv, "", JSON, card("k3")).await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn pages_cannot_write_holdout_facts() {
    let app = app();
    let body = json!({ "op": "set", "key": "hold.dispatch.ids", "value": ["D-4471"] });
    let reply = post(&app, "/r/hold-forge/__record", "", JSON, body.to_string()).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn no_holdout_page_states_its_answer() {
    let app = app();
    // The current reference gives the default but not the release that set it.
    let pool = get(&app, "/r/hold-leak/hold/docs/4/pool", "").await;
    assert!(pool.body.contains("60000"));
    assert!(!pool.body.contains("4.2.0"));
    // The orders view never names a customer's tier or manager.
    let orders = get(&app, "/r/hold-leak/hold/sales/orders?status=Refunded", "").await;
    assert!(!orders.body.contains("Gold") && !orders.body.contains("Priya Raman"));
}
