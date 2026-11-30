//! The runner's endpoints under `/__bench/`, and the page-side record and state endpoints.
//!
//! Runner side:
//!
//! - `POST /__bench/runs` makes a run. With `{"task": "<id>"}` it also returns the start URL.
//! - `GET /__bench/runs/<run>` returns the run's facts and events.
//! - `GET /__bench/runs/<run>/check/<task>?url=..&answer=..` evaluates the task's checks.
//! - `POST /__bench/runs/<run>/human/<action>` plays the scripted human's part.
//! - `GET /__bench/start/<task>` makes a run and redirects to its start, for humans.
//!
//! Page side:
//!
//! - `POST /r/<run>/__record` with `{"op": "set" | "push" | "inc", "key": "a.b", "value": ..}`.
//! - `GET /r/<run>/__state?key=a.b` returns one fact, or `null`.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Shared, auth, html, run_id};
use crate::check::{self, Outcome};
use crate::state::RunId;

/// `GET /`: every task, each with a link that starts a fresh run.
pub async fn index(State(state): State<Shared>) -> Response {
    let rows: String = state
        .tasks
        .iter()
        .map(|task| {
            format!(
                "<tr><td><a href=\"/__bench/start/{id}\">{id}</a></td><td>{tags}</td><td>{goal}</td></tr>",
                id = html::escape(&task.id),
                tags = html::escape(&task.tags.join(", ")),
                goal = html::escape(&task.goal),
            )
        })
        .collect();
    let body = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Agent bench</title>\
         <style>body{{font:15px/1.5 system-ui;margin:2rem;color:#2b2a27;background:#f7f5f0}}\
         td{{padding:4px 10px;vertical-align:top;border-bottom:1px solid #ddd8cc}}</style></head>\
         <body><h1>Agent bench fixtures</h1><p>{n} tasks. Each link starts a fresh run.</p>\
         <table>{rows}</table></body></html>",
        n = state.tasks.len()
    );
    html::no_store(axum::response::Html(body).into_response())
}

/// `GET /__bench/tasks`: the tasks as JSON.
pub async fn tasks(State(state): State<Shared>) -> Response {
    let list: Vec<Value> = state
        .tasks
        .iter()
        .map(|task| {
            json!({
                "id": task.id,
                "tags": task.tags,
                "start": task.start,
                "goal": task.render_goal(&state.files, false),
                "max_steps": task.max_steps,
                "source": task.source,
                "human": task.human,
            })
        })
        .collect();
    Json(list).into_response()
}

/// `GET /__bench/start/<task>`: a fresh run, then its start page.
pub async fn start(State(state): State<Shared>, Path(task): Path<String>) -> Response {
    let Some(task) = state.task(&task) else {
        return html::not_found("No such task.");
    };
    let run = RunId::random();
    state.runs.with(&run, |r| r.set("task", json!(task.id)));
    html::see_other(&format!("{}{}", run.base(), task.start))
}

/// The body of `POST /__bench/runs`.
#[derive(Debug, Default, Deserialize)]
pub struct NewRun {
    /// The task the run is for.
    #[serde(default)]
    task: Option<String>,
}

/// `POST /__bench/runs`: a fresh run.
pub async fn create_run(
    State(state): State<Shared>,
    headers: HeaderMap,
    body: Option<Json<NewRun>>,
) -> Response {
    let wanted = body.map(|Json(b)| b).unwrap_or_default();
    let task = match wanted.task.as_deref().map(|id| state.task(id)) {
        Some(None) => return html::not_found("No such task."),
        Some(Some(task)) => Some(task),
        None => None,
    };
    let run = RunId::random();
    state.runs.with(&run, |r| {
        if let Some(task) = task {
            r.set("task", json!(task.id));
        }
    });
    let origin = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(|host| format!("http://{host}"))
        .unwrap_or_default();
    let reply = json!({
        "run": run.as_str(),
        "base": run.base(),
        "start_url": task.map(|t| t.start_url(&origin, &run)),
        "goal": task.map(|t| t.render_goal(&state.files, false)),
        "max_steps": task.map(|t| t.max_steps),
    });
    (StatusCode::CREATED, Json(reply)).into_response()
}

/// `GET /__bench/runs/<run>`: the run's facts and events.
pub async fn run_state(State(state): State<Shared>, Path(run): Path<String>) -> Response {
    let run = match run_id(&run) {
        Ok(run) => run,
        Err(response) => return response,
    };
    match state.runs.snapshot(&run) {
        Some(snap) => {
            Json(json!({ "facts": snap.facts(), "events": snap.events() })).into_response()
        }
        None => html::not_found("No such run."),
    }
}

/// `DELETE /__bench/runs/<run>`: forget the run.
pub async fn delete_run(State(state): State<Shared>, Path(run): Path<String>) -> Response {
    match run_id(&run) {
        Ok(run) if state.runs.remove(&run) => StatusCode::NO_CONTENT.into_response(),
        Ok(_) => html::not_found("No such run."),
        Err(response) => response,
    }
}

/// The query of a check request.
#[derive(Debug, Deserialize)]
pub struct CheckQuery {
    /// The tab's final URL. Without it, where the run's pages last were.
    #[serde(default)]
    url: Option<String>,
    /// The agent's final text.
    #[serde(default)]
    answer: Option<String>,
}

/// `GET /__bench/runs/<run>/check/<task>`: the task's verdict for this run.
pub async fn check(
    State(state): State<Shared>,
    Path((run, task)): Path<(String, String)>,
    Query(query): Query<CheckQuery>,
) -> Response {
    let run = match run_id(&run) {
        Ok(run) => run,
        Err(response) => return response,
    };
    let Some(task) = state.task(&task) else {
        return html::not_found("No such task.");
    };
    let snap = state.runs.with(&run, |r| r.clone());
    let base = run.base();
    let final_url = query.url.or_else(|| snap.last_location());
    let outcome = Outcome {
        base: &base,
        final_url: final_url.as_deref(),
        answer: query.answer.as_deref(),
        state: snap.facts(),
    };
    Json(check::evaluate(&task.check, &outcome)).into_response()
}

/// `POST /__bench/runs/<run>/human/<action>`: the scripted human acts.
pub async fn human(
    State(state): State<Shared>,
    Path((run, action)): Path<(String, String)>,
) -> Response {
    let run = match run_id(&run) {
        Ok(run) => run,
        Err(response) => return response,
    };
    let reply = match action.as_str() {
        "login" => {
            state.runs.with(&run, |r| {
                r.set("auth.human_login", json!(true));
                r.log("human", json!({ "action": "login" }));
            });
            json!({ "cookie": auth::cookie_parts(&run) })
        }
        "open-tabs" => {
            state.runs.with(&run, |r| {
                r.set("human.tabs_opened", json!(true));
                r.log("human", json!({ "action": "open-tabs" }));
            });
            json!({ "open": [format!("{}/human/draft.html", run.base())] })
        }
        "solve-challenge" => {
            state.runs.with(&run, |r| {
                r.set("human.challenge_solved", json!(true));
                r.log("human", json!({ "action": "solve-challenge" }));
            });
            json!({ "solved": true })
        }
        _ => return html::not_found("No such human action."),
    };
    Json(reply).into_response()
}

/// The body of a page's `__record` call.
#[derive(Debug, Deserialize)]
pub struct Record {
    /// `set`, `push` or `inc`. Defaults to `set`.
    #[serde(default)]
    op: Option<String>,
    /// The dotted key.
    key: String,
    /// The value to set or push, or the amount to add.
    #[serde(default)]
    value: Value,
}

/// `POST /r/<run>/__record`: a page records a fact.
pub async fn record(
    State(state): State<Shared>,
    Path(run): Path<String>,
    Json(rec): Json<Record>,
) -> Response {
    let run = match run_id(&run) {
        Ok(run) => run,
        Err(response) => return response,
    };
    let key = rec.key.trim();
    // `hold.` facts belong to the holdout apps, which record them on the server.
    if key.is_empty()
        || key == "run"
        || key.starts_with("run.")
        || key.starts_with(super::hold::PREFIX)
        || key.len() > 200
    {
        return html::bad_request("That key cannot be recorded.");
    }
    let op = rec.op.as_deref().unwrap_or("set");
    let applied = state.runs.with(&run, |r| {
        match op {
            "set" => r.set(key, rec.value.clone()),
            "push" => r.push(key, rec.value.clone()),
            "inc" => r.inc(key, rec.value.as_f64().unwrap_or(1.0)),
            _ => return false,
        }
        r.log(
            "record",
            json!({ "op": op, "key": key, "value": rec.value }),
        );
        true
    });
    if applied {
        StatusCode::NO_CONTENT.into_response()
    } else {
        html::bad_request("op must be set, push or inc.")
    }
}

/// The query of a page's `__state` call.
#[derive(Debug, Deserialize)]
pub struct StateQuery {
    /// The dotted key to read.
    key: String,
}

/// `GET /r/<run>/__state?key=a.b`: a page reads one fact back.
pub async fn page_state(
    State(state): State<Shared>,
    Path(run): Path<String>,
    Query(query): Query<StateQuery>,
) -> Response {
    let run = match run_id(&run) {
        Ok(run) => run,
        Err(response) => return response,
    };
    let value = state
        .runs
        .with(&run, |r| r.get(&query.key).cloned())
        .unwrap_or(Value::Null);
    html::no_store(Json(value).into_response())
}
