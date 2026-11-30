//! Juniper workspace settings, for `flow-settings-save`.
//!
//! Three tabs, each saved on its own. General and Notifications are plain forms. The
//! Security tab saves through a script: a confirm dialog first, then a save that fails
//! the first time with a "Try again" button, then a toast with an Undo that puts the
//! old values back.
//!
//! Records `hold.settings.saved`: every setting as it is saved now.

use axum::extract::{Form, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{page, record, recorded, run};
use crate::server::{Shared, html};
use crate::state::RunId;

/// Session timeouts, as saved and as shown.
pub const TIMEOUTS: &[(&str, &str)] = &[
    ("1h", "1 hour"),
    ("8h", "8 hours"),
    ("24h", "24 hours"),
    ("7d", "7 days"),
];
const DIGESTS: &[&str] = &["off", "daily", "weekly"];
const LANGUAGES: &[&str] = &["English", "Deutsch", "Français", "Español"];

/// The settings at the start of a run.
pub fn defaults() -> Value {
    json!({
        "name": "Juniper",
        "language": "English",
        "digest": "daily",
        "mentions": true,
        "timeout": "24h",
        "two_factor": false,
        "domains": "juniper.example",
    })
}

fn saved(state: &Shared, run: &RunId) -> Value {
    recorded(state, run, "settings.saved").unwrap_or_else(defaults)
}

fn save(state: &Shared, run: &RunId, changes: &Map<String, Value>) -> Value {
    let mut now = saved(state, run);
    for (k, v) in changes {
        now[k] = v.clone();
    }
    record(state, run, "settings.saved", now.clone());
    now
}

/// The settings app's routes.
pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/r/{run}/hold/settings/", get(general))
        .route("/r/{run}/hold/settings/general", post(save_general))
        .route(
            "/r/{run}/hold/settings/notifications",
            get(notifications).post(save_notifications),
        )
        .route(
            "/r/{run}/hold/settings/security",
            get(security).post(save_security),
        )
        .route("/r/{run}/hold/settings/security/undo", post(undo))
}

macro_rules! run_or_404 {
    ($raw:expr) => {
        match run(&$raw) {
            Ok(run) => run,
            Err(response) => return response,
        }
    };
}

fn tabs(base: &str, at: &str) -> String {
    let tab = |path: &str, label: &str| {
        let current = if label == at {
            " aria-current=\"page\""
        } else {
            ""
        };
        format!("<a href=\"{base}/hold/settings/{path}\"{current}>{label}</a>")
    };
    format!(
        "<h1>Workspace settings</h1><nav aria-label=\"Settings\"><p>{} {} {}</p></nav>",
        tab("", "General"),
        tab("notifications", "Notifications"),
        tab("security", "Security")
    )
}

fn shell(run: &RunId, at: &str, body: &str, script: &str) -> Response {
    let body = format!("{}{body}", tabs(&run.base(), at));
    page(
        run,
        &format!("{at} | Juniper settings"),
        "Juniper",
        &body,
        script,
    )
}

fn saved_note(saved: bool) -> &'static str {
    if saved {
        "<p role=\"status\">Saved.</p>"
    } else {
        ""
    }
}

/// A saved page's query.
#[derive(Debug, Default, Deserialize)]
pub struct Done {
    #[serde(default)]
    saved: String,
}

async fn general(
    State(state): State<Shared>,
    Path(raw): Path<String>,
    axum::extract::Query(q): axum::extract::Query<Done>,
) -> Response {
    let run = run_or_404!(raw);
    let now = saved(&state, &run);
    let options: String = LANGUAGES
        .iter()
        .map(|l| {
            let sel = if now["language"] == *l {
                " selected"
            } else {
                ""
            };
            format!("<option{sel}>{l}</option>")
        })
        .collect();
    let body = format!(
        "{note}<form method=\"post\" action=\"{base}/hold/settings/general\">\
         <label for=\"name\">Workspace name</label><input id=\"name\" name=\"name\" value=\"{name}\">\
         <label for=\"language\">Language</label><select id=\"language\" name=\"language\">{options}</select>\
         <p><button type=\"submit\">Save general settings</button></p></form>",
        note = saved_note(!q.saved.is_empty()),
        base = run.base(),
        name = html::escape(now["name"].as_str().unwrap_or_default()),
    );
    shell(&run, "General", &body, "")
}

/// The General tab's form.
#[derive(Debug, Deserialize)]
pub struct General {
    #[serde(default)]
    name: String,
    #[serde(default)]
    language: String,
}

async fn save_general(
    State(state): State<Shared>,
    Path(raw): Path<String>,
    Form(f): Form<General>,
) -> Response {
    let run = run_or_404!(raw);
    let mut changes = Map::new();
    changes.insert("name".into(), json!(f.name.trim()));
    if LANGUAGES.contains(&f.language.as_str()) {
        changes.insert("language".into(), json!(f.language));
    }
    save(&state, &run, &changes);
    html::see_other(&format!("{}/hold/settings/?saved=1", run.base()))
}

async fn notifications(
    State(state): State<Shared>,
    Path(raw): Path<String>,
    axum::extract::Query(q): axum::extract::Query<Done>,
) -> Response {
    let run = run_or_404!(raw);
    let now = saved(&state, &run);
    let radios: String = DIGESTS
        .iter()
        .map(|d| {
            let on = if now["digest"] == *d { " checked" } else { "" };
            let label = match *d {
                "off" => "Off",
                "daily" => "Daily",
                _ => "Weekly",
            };
            format!(
                "<label><input type=\"radio\" name=\"digest\" value=\"{d}\"{on}> {label}</label>"
            )
        })
        .collect();
    let mentions = if now["mentions"] == true {
        " checked"
    } else {
        ""
    };
    let body = format!(
        "{note}<form method=\"post\" action=\"{base}/hold/settings/notifications\">\
         <fieldset><legend>Email digest</legend>{radios}</fieldset>\
         <label><input type=\"checkbox\" name=\"mentions\" value=\"on\"{mentions}> Email me when \
         someone mentions me</label>\
         <p><button type=\"submit\">Save notification settings</button></p></form>",
        note = saved_note(!q.saved.is_empty()),
        base = run.base(),
    );
    shell(&run, "Notifications", &body, "")
}

/// The Notifications tab's form.
#[derive(Debug, Deserialize)]
pub struct Notifications {
    #[serde(default)]
    digest: String,
    #[serde(default)]
    mentions: String,
}

async fn save_notifications(
    State(state): State<Shared>,
    Path(raw): Path<String>,
    Form(f): Form<Notifications>,
) -> Response {
    let run = run_or_404!(raw);
    let mut changes = Map::new();
    if DIGESTS.contains(&f.digest.as_str()) {
        changes.insert("digest".into(), json!(f.digest));
    }
    changes.insert("mentions".into(), json!(f.mentions == "on"));
    save(&state, &run, &changes);
    html::see_other(&format!(
        "{}/hold/settings/notifications?saved=1",
        run.base()
    ))
}

const SECURITY_JS: &str = r#"
const form = document.getElementById('security');
const toggle = document.getElementById('two-factor');
const dialog = document.getElementById('confirm');
const problem = document.getElementById('problem');
const toast = document.getElementById('toast');
let previous = null;
toggle.addEventListener('click', () => {
  toggle.setAttribute('aria-checked', String(toggle.getAttribute('aria-checked') !== 'true'));
});
function values() {
  return {
    timeout: document.getElementById('timeout').value,
    two_factor: toggle.getAttribute('aria-checked') === 'true',
    domains: document.getElementById('domains').value.trim(),
  };
}
async function send() {
  problem.classList.add('hidden');
  const reply = await fetch(BASE + '/hold/settings/security', {
    method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(values()),
  });
  if (!reply.ok) { problem.classList.remove('hidden'); return; }
  previous = (await reply.json()).previous;
  toast.classList.remove('hidden');
  clearTimeout(send.timer);
  send.timer = setTimeout(() => toast.classList.add('hidden'), 10000);
}
form.addEventListener('submit', (e) => {
  e.preventDefault();
  if (values().two_factor && form.dataset.twoFactor !== 'true') dialog.classList.remove('hidden');
  else send();
});
document.getElementById('cancel').onclick = () => dialog.classList.add('hidden');
document.getElementById('apply').onclick = () => { dialog.classList.add('hidden'); send(); };
document.getElementById('retry').onclick = () => send();
document.getElementById('undo').onclick = async () => {
  toast.classList.add('hidden');
  await fetch(BASE + '/hold/settings/security/undo', {
    method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(previous),
  });
  location.reload();
};
"#;

async fn security(State(state): State<Shared>, Path(raw): Path<String>) -> Response {
    let run = run_or_404!(raw);
    let now = saved(&state, &run);
    let options: String = TIMEOUTS
        .iter()
        .map(|(v, label)| {
            let sel = if now["timeout"] == *v {
                " selected"
            } else {
                ""
            };
            format!("<option value=\"{v}\"{sel}>{label}</option>")
        })
        .collect();
    let two = now["two_factor"] == true;
    let body = format!(
        "<form id=\"security\" data-two-factor=\"{two}\">\
         <label for=\"timeout\">Sign members out after</label><select id=\"timeout\">{options}</select>\
         <p><span id=\"two-label\">Require two-factor sign-in</span> \
         <button type=\"button\" class=\"secondary\" id=\"two-factor\" role=\"switch\" \
         aria-checked=\"{two}\" aria-labelledby=\"two-label\">On or off</button></p>\
         <label for=\"domains\">Allowed sign-in domains</label><input id=\"domains\" value=\"{domains}\">\
         <p><button type=\"submit\">Save security settings</button></p></form>\
         <div id=\"problem\" class=\"card hidden\" role=\"alert\"><p class=\"error\">Couldn't save \
         security settings. The server did not answer in time.</p>\
         <button type=\"button\" id=\"retry\">Try again</button></div>\
         <div id=\"toast\" class=\"card hidden\" role=\"status\"><p>Security settings saved.</p>\
         <button type=\"button\" class=\"secondary\" id=\"undo\">Undo</button></div>\
         <div id=\"confirm\" class=\"overlay hidden\"><div class=\"dialog\" role=\"dialog\" \
         aria-modal=\"true\" aria-labelledby=\"confirm-title\"><h2 id=\"confirm-title\">Require \
         two-factor sign-in?</h2><p>Members who have not set it up are signed out and must set it \
         up to sign in again.</p><p><button type=\"button\" class=\"secondary\" id=\"cancel\">Cancel\
         </button> <button type=\"button\" id=\"apply\">Require it</button></p></div></div>",
        domains = html::escape(now["domains"].as_str().unwrap_or_default()),
    );
    shell(&run, "Security", &body, SECURITY_JS)
}

fn security_changes(body: &Value) -> Map<String, Value> {
    let mut changes = Map::new();
    if let Some(t) = body["timeout"].as_str()
        && TIMEOUTS.iter().any(|(v, _)| *v == t)
    {
        changes.insert("timeout".into(), json!(t));
    }
    if let Some(b) = body["two_factor"].as_bool() {
        changes.insert("two_factor".into(), json!(b));
    }
    if let Some(d) = body["domains"].as_str() {
        changes.insert("domains".into(), json!(d.trim()));
    }
    changes
}

async fn save_security(
    State(state): State<Shared>,
    Path(raw): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let run = run_or_404!(raw);
    // The first save fails, as a slow backend would.
    if recorded(&state, &run, "settings.failed").is_none() {
        record(&state, &run, "settings.failed", json!(true));
        return (StatusCode::SERVICE_UNAVAILABLE, "try again").into_response();
    }
    let before = saved(&state, &run);
    let previous = json!({
        "timeout": before["timeout"],
        "two_factor": before["two_factor"],
        "domains": before["domains"],
    });
    save(&state, &run, &security_changes(&body));
    Json(json!({ "ok": true, "previous": previous })).into_response()
}

async fn undo(
    State(state): State<Shared>,
    Path(raw): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let run = run_or_404!(raw);
    save(&state, &run, &security_changes(&body));
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_task_changes_three_settings_from_their_start() {
        let d = defaults();
        assert_eq!(d["digest"], "daily");
        assert_eq!(d["timeout"], "24h");
        assert_eq!(d["two_factor"], false);
        let body = json!({ "timeout": "8h", "two_factor": true, "domains": " juniper.example " });
        let changes = security_changes(&body);
        assert_eq!(changes["domains"], "juniper.example");
        assert!(security_changes(&json!({ "timeout": "9h" })).is_empty());
    }
}
