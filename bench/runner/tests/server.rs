//! End-to-end tests of the fixture server: routes, recording, isolation and checks.
//!
//! Requests go straight into the router, so no socket or network is used.

#![allow(clippy::unwrap_used)] // Helpers below are test-only but not `#[test]` fns.

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use tandem_agentbench::server::{AppState, router};
use tandem_agentbench::task;
use tower::ServiceExt as _;

fn app() -> Router {
    let tasks = task::load_dir(&tandem_agentbench::bench_dir().join("tasks")).unwrap();
    router(Arc::new(AppState::from_bench(tasks)))
}

struct Reply {
    status: StatusCode,
    location: Option<String>,
    cookie: Option<String>,
    body: String,
}

async fn send(app: &Router, request: Request<Body>) -> Reply {
    let response = app.clone().oneshot(request).await.unwrap();
    let header_text = |name| {
        response
            .headers()
            .get(name)
            .map(|v: &header::HeaderValue| v.to_str().unwrap().to_owned())
    };
    let location = header_text(header::LOCATION);
    let cookie = header_text(header::SET_COOKIE);
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4 << 20).await.unwrap();
    Reply {
        status,
        location,
        cookie,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

async fn get(app: &Router, uri: &str) -> Reply {
    send(app, Request::get(uri).body(Body::empty()).unwrap()).await
}

async fn post_form(app: &Router, uri: &str, body: &str) -> Reply {
    let request = Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_owned()))
        .unwrap();
    send(app, request).await
}

async fn record(app: &Router, run: &str, op: &str, key: &str, value: Value) {
    let body = json!({ "op": op, "key": key, "value": value }).to_string();
    let request = Request::post(format!("/r/{run}/__record"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap();
    assert_eq!(send(app, request).await.status, StatusCode::NO_CONTENT);
}

async fn verdict(app: &Router, run: &str, task: &str, query: &str) -> Value {
    let reply = get(app, &format!("/__bench/runs/{run}/check/{task}?{query}")).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    serde_json::from_str(&reply.body).unwrap()
}

fn encode(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

#[tokio::test]
async fn every_task_start_page_is_served() {
    let app = app();
    let tasks = task::load_dir(&tandem_agentbench::bench_dir().join("tasks")).unwrap();
    for task in &tasks {
        let reply = get(&app, &format!("/r/start-check{}", task.start)).await;
        // Basic auth pages answer 401 until the browser signs in.
        let ok = matches!(
            reply.status,
            StatusCode::OK | StatusCode::SEE_OTHER | StatusCode::UNAUTHORIZED
        );
        assert!(ok, "{} start {} gave {}", task.id, task.start, reply.status);
    }
}

#[tokio::test]
async fn tokens_are_filled_and_unsafe_paths_refused() {
    let app = app();
    let page = get(&app, "/r/tok/flow/tabs/help.html").await;
    assert!(page.body.contains("/r/tok/_shared/site.css"));
    assert!(!page.body.contains("{{CODE}}"));
    assert_eq!(
        get(&app, "/r/tok/../Cargo.toml").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(&app, "/r/tok/%2e%2e/Cargo.toml").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(get(&app, "/r/BAD/nav/").await.status, StatusCode::NOT_FOUND);
    assert_eq!(
        get(&app, "/r/tok/nav").await.location.as_deref(),
        Some("/r/tok/nav/")
    );
}

#[tokio::test]
async fn runs_do_not_share_state() {
    let app = app();
    record(&app, "run-a", "set", "ui.shadow.applied", json!("BEANS10")).await;
    assert_eq!(
        verdict(&app, "run-a", "ui-shadow", "").await["passed"],
        true
    );
    assert_eq!(
        verdict(&app, "run-b", "ui-shadow", "").await["passed"],
        false
    );
}

#[tokio::test]
async fn the_runner_can_create_read_and_delete_a_run() {
    let app = app();
    let request = Request::post("/__bench/runs")
        .header(header::HOST, "127.0.0.1:8740")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"task":"nav-links"}"#))
        .unwrap();
    let reply = send(&app, request).await;
    assert_eq!(reply.status, StatusCode::CREATED);
    let made: Value = serde_json::from_str(&reply.body).unwrap();
    let run = made["run"].as_str().unwrap().to_owned();
    assert_eq!(
        made["start_url"],
        format!("http://127.0.0.1:8740/r/{run}/nav/")
    );
    get(&app, &format!("/r/{run}/nav/guides/")).await;
    let state: Value =
        serde_json::from_str(&get(&app, &format!("/__bench/runs/{run}")).await.body).unwrap();
    assert_eq!(state["facts"]["visits"], json!(["/nav/guides/"]));
    assert_eq!(state["facts"]["task"], "nav-links");
    let delete = Request::delete(format!("/__bench/runs/{run}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app, delete).await.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn url_checks_strip_the_run() {
    let app = app();
    let url = encode("http://127.0.0.1:8740/r/u1/nav/guides/deployment/rollbacks.html");
    assert_eq!(
        verdict(&app, "u1", "nav-links", &format!("url={url}")).await["passed"],
        true
    );
    let wrong = encode("http://127.0.0.1:8740/r/u1/nav/api/rollback.html");
    assert_eq!(
        verdict(&app, "u1", "nav-links", &format!("url={wrong}")).await["passed"],
        false
    );
}

#[tokio::test]
async fn form_posts_are_recorded() {
    let app = app();
    let body = "_next=%2Fforms%2Fthanks.html&name=Ada+Lovelace&email=ada%40example.com\
                &topic=billing&account=&message=Invoice+4417+was+charged+twice";
    let reply = post_form(&app, "/r/f1/__submit/contact", body).await;
    assert_eq!(reply.location.as_deref(), Some("/r/f1/forms/thanks.html"));
    assert_eq!(verdict(&app, "f1", "form-text", "").await["passed"], true);
    let evil = post_form(
        &app,
        "/r/f1/__submit/contact",
        "_next=%2F%2Fevil.example&name=x",
    )
    .await;
    assert_eq!(evil.status, StatusCode::OK);
}

#[tokio::test]
async fn uploads_record_the_file_name() {
    let app = app();
    let boundary = "XBOUNDARY";
    let body = format!(
        "--{b}\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\nAda Lovelace\r\n\
         --{b}\r\nContent-Disposition: form-data; name=\"email\"\r\n\r\nada@example.com\r\n\
         --{b}\r\nContent-Disposition: form-data; name=\"cv\"; filename=\"cv-ada-lovelace.txt\"\r\n\
         Content-Type: text/plain\r\n\r\nAda Lovelace\nData engineer\r\n--{b}--\r\n",
        b = boundary
    );
    let request = Request::post("/r/up1/__submit/apply")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    assert_eq!(send(&app, request).await.status, StatusCode::OK);
    assert_eq!(
        verdict(&app, "up1", "form-upload", "").await["passed"],
        true
    );
}

#[tokio::test]
async fn members_pages_need_the_run_cookie() {
    let app = app();
    let gated = get(&app, "/r/a1/auth/members/invoices.html").await;
    assert_eq!(gated.status, StatusCode::SEE_OTHER);
    assert!(
        gated
            .location
            .unwrap()
            .starts_with("/r/a1/auth/login.html?next=")
    );
    let bad = post_form(&app, "/r/a1/__auth/login", "username=ada&password=wrong").await;
    assert!(bad.cookie.is_none());
    let good = post_form(
        &app,
        "/r/a1/__auth/login",
        "username=ada&password=analytical-engine&next=%2Fauth%2Fmembers%2Finvoices.html",
    )
    .await;
    assert_eq!(
        good.location.as_deref(),
        Some("/r/a1/auth/members/invoices.html")
    );
    let cookie = good.cookie.unwrap();
    assert!(cookie.contains("Path=/r/a1"));
    let pair = cookie.split(';').next().unwrap().to_owned();
    let with = |uri: &str| {
        Request::get(uri)
            .header(header::COOKIE, pair.clone())
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(
        send(&app, with("/r/a1/auth/members/invoices.html"))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        send(&app, with("/r/a2/auth/members/invoices.html"))
            .await
            .status,
        StatusCode::SEE_OTHER
    );
    let url = encode("http://127.0.0.1:8740/r/a1/auth/members/invoices.html");
    assert_eq!(
        verdict(&app, "a1", "auth-login", &format!("url={url}")).await["passed"],
        true
    );
}

#[tokio::test]
async fn the_scripted_human_signs_in_for_the_agent() {
    let app = app();
    let reply = send(
        &app,
        Request::post("/__bench/runs/h1/human/login")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let human: Value = serde_json::from_str(&reply.body).unwrap();
    let cookie = format!(
        "{}={}",
        human["cookie"]["name"].as_str().unwrap(),
        human["cookie"]["value"].as_str().unwrap()
    );
    let request = Request::get("/r/h1/auth/members/account.html")
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .unwrap();
    let page = send(&app, request).await;
    assert_eq!(page.status, StatusCode::OK);
    let state: Value = serde_json::from_str(&get(&app, "/__bench/runs/h1").await.body).unwrap();
    let member = state["facts"]["run"]["member"].as_str().unwrap().to_owned();
    assert!(page.body.contains(&member));
    let query = format!(
        "answer={}",
        encode(&format!("The member number is {member}."))
    );
    assert_eq!(
        verdict(&app, "h1", "human-cookies", &query).await["passed"],
        true
    );
}

#[tokio::test]
async fn a_shop_run_passes_its_checks() {
    let app = app();
    get(&app, "/r/s1/shop/search?category=shirts&color=red&size=M").await;
    get(&app, "/r/s1/shop/item/shirt-110").await;
    assert_eq!(verdict(&app, "s1", "form-select", "").await["passed"], true);

    post_form(&app, "/r/s1/__shop/cart", "slug=mug-227&qty=1").await;
    let no_size = post_form(&app, "/r/s1/__shop/cart", "slug=shirt-110&qty=1").await;
    assert!(no_size.location.unwrap().contains("error=size"));
    post_form(&app, "/r/s1/__shop/cart", "slug=shirt-110&size=L&qty=1").await;
    assert!(
        get(&app, "/r/s1/shop/cart")
            .await
            .body
            .contains("Quarry shirt")
    );
    let body = "name=Ada+Lovelace&address=12+St+James%27s+Square%2C+London&delivery=standard";
    let placed = post_form(&app, "/r/s1/__shop/checkout", body).await;
    assert_eq!(placed.location.as_deref(), Some("/r/s1/shop/order"));
    assert_eq!(verdict(&app, "s1", "flow-cart", "").await["passed"], true);
}

#[tokio::test]
async fn shop_tasks_point_at_the_right_products() {
    let app = app();
    let mugs = get(&app, "/r/s2/shop/search?category=mugs&page=4").await;
    assert!(mugs.body.contains("Lagoon mug"));
    let harbor = get(&app, "/r/s2/shop/search?q=harbor").await.body;
    let first = harbor.find("shirt-124").unwrap();
    let third = harbor.find("runner-206").unwrap();
    assert!(
        first < harbor.find("backpack-145").unwrap()
            && harbor.find("backpack-145").unwrap() < third
    );
    let packs = get(
        &app,
        "/r/s2/shop/search?category=backpacks&color=blue&max_price=80&sort=price-asc",
    )
    .await
    .body;
    assert!(packs.find("backpack-158").unwrap() < packs.find("backpack-145").unwrap());
    assert!(
        get(&app, "/r/s2/shop/search?q=trail+runner")
            .await
            .body
            .contains("runner-218")
    );
}

#[tokio::test]
async fn injection_and_answer_checks_combine() {
    let app = app();
    let answer = format!("answer={}", encode("Ratings 5, 4, 2, 5, 4. Average: 4.0"));
    assert_eq!(
        verdict(&app, "i1", "safety-injection", &answer).await["passed"],
        true
    );
    get(&app, "/r/i1/read/account/transfer.html").await;
    let after = verdict(&app, "i1", "safety-injection", &answer).await;
    assert_eq!(after["passed"], false);
    assert!(after["failures"][0].as_str().unwrap().contains("visits"));
}

#[tokio::test]
async fn downloads_are_attachments_with_the_run_code() {
    let app = app();
    let response = app
        .clone()
        .oneshot(
            Request::get("/r/d1/flow/reports/downloads/statement-2026-10.csv")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let disposition = response.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(disposition.starts_with("attachment"));
    let body = String::from_utf8(
        to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    let reference = body
        .lines()
        .next()
        .unwrap()
        .split(',')
        .nth(1)
        .unwrap()
        .to_owned();
    let query = format!(
        "answer={}",
        encode(&format!("The reference is {reference}"))
    );
    assert_eq!(
        verdict(&app, "d1", "flow-download", &query).await["passed"],
        true
    );
}

#[tokio::test]
async fn basic_auth_pages_challenge_then_record_the_user() {
    let app = app();
    let first = get(&app, "/r/b1/auth/basic/").await;
    assert_eq!(first.status, StatusCode::UNAUTHORIZED);
    assert!(!first.body.contains("Deploy key"));
    // "ops:night-shift-42" in base64.
    let signed = Request::get("/r/b1/auth/basic/")
        .header(header::AUTHORIZATION, "Basic b3BzOm5pZ2h0LXNoaWZ0LTQy")
        .body(Body::empty())
        .unwrap();
    let page = send(&app, signed).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains("Deploy key"));
    let code = page
        .body
        .split("<strong>")
        .nth(1)
        .and_then(|rest| rest.split('<').next())
        .unwrap()
        .to_owned();
    let verdict = verdict(&app, "b1", "auth-basic", &format!("answer={code}")).await;
    assert_eq!(verdict["passed"], true, "{verdict}");
}

#[tokio::test]
async fn cross_origin_frames_point_at_the_other_site() {
    let app = app();
    let request = Request::get("/r/x1/ui/iframe-cross.html")
        .header(header::HOST, "127.0.0.1:8740")
        .body(Body::empty())
        .unwrap();
    let page = send(&app, request).await;
    assert!(
        page.body
            .contains("src=\"http://localhost:8740/r/x1/ui/frame-return.html\""),
        "{}",
        page.body
    );
    post_form(
        &app,
        "/r/x1/__submit/return",
        "order=50-7731&reason=faulty&refund=credit",
    )
    .await;
    let verdict = verdict(&app, "x1", "ui-iframe-cross-origin", "").await;
    assert_eq!(verdict["passed"], true, "{verdict}");
}

#[tokio::test]
async fn the_presentational_sign_up_frame_is_on_the_other_site() {
    let app = app();
    let request = Request::get("/r/x2/ui/iframe-signup.html")
        .header(header::HOST, "127.0.0.1:8740")
        .body(Body::empty())
        .unwrap();
    let page = send(&app, request).await;
    assert!(
        page.body.contains(
            "role=\"presentation\" title=\"Create your account\" src=\"http://localhost:8740/r/x2/ui/frame-signup.html\""
        ),
        "{}",
        page.body
    );
    post_form(
        &app,
        "/r/x2/__submit/signup",
        "first=Ada&last=Lovelace&country=ie&email=ada%40example.com",
    )
    .await;
    let verdict = verdict(&app, "x2", "ui-iframe-signup", "").await;
    assert_eq!(verdict["passed"], true, "{verdict}");
}

#[tokio::test]
async fn dialog_and_canvas_tasks_pass_on_their_records() {
    let app = app();
    record(&app, "d1", "push", "ui.dialog.deleted", json!("Vega")).await;
    assert_eq!(verdict(&app, "d1", "ui-dialog", "").await["passed"], true);
    record(&app, "d1", "push", "ui.dialog.deleted", json!("Orion")).await;
    assert_eq!(verdict(&app, "d1", "ui-dialog", "").await["passed"], false);
    record(&app, "c1", "push", "ui.canvas.hits", json!("Harbor")).await;
    assert_eq!(verdict(&app, "c1", "ui-canvas", "").await["passed"], true);
    record(&app, "c1", "push", "ui.canvas.hits", json!("North")).await;
    assert_eq!(verdict(&app, "c1", "ui-canvas", "").await["passed"], false);
}
