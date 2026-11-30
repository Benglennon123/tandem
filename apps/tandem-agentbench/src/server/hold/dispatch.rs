//! Relay dispatch: a live delivery table, for `ui-live-dispatch`.
//!
//! The table draws itself again every second, from scratch, sorted by ETA, and ETAs
//! drift, so rows change places and every node is new. An alert bar above the table
//! grows and shrinks, which moves the table, and a sticky banner covers the bottom of
//! the window until it is dismissed. A row's edits survive the redraws, and its Save
//! button sends them.
//!
//! Records `hold.dispatch.saved`: each saved delivery's driver and priority, and
//! `hold.dispatch.ids`: the saved deliveries.

use std::sync::OnceLock;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Rng, page, record, recorded, run};
use crate::server::Shared;

/// The drivers, in the order the picker lists them.
pub const DRIVERS: &[&str] = &[
    "Unassigned",
    "Amara Diallo",
    "Ben Okoro",
    "Chen Wei",
    "Priya Natarajan",
    "Priya Nair",
    "Lukas Brandt",
    "Sofia Marin",
];
const STREETS: &[&str] = &[
    "Harbour Rd",
    "Mill Lane",
    "Station St",
    "Kings Ave",
    "Orchard Way",
    "Quay St",
    "Elm Row",
    "Bridge St",
    "Canal Walk",
    "Market Sq",
];
const ALERTS: &[&str] = &[
    "Roadworks on Bridge St add about 6 minutes.",
    "Van 12 is back in service.",
    "Heavy rain expected after 3pm.",
    "Depot B loading bay 2 is closed.",
    "Route 7 is running 4 minutes late.",
    "New pickup added for Market Sq.",
];

/// One delivery at the start.
#[derive(Debug, Clone)]
pub struct Delivery {
    /// Such as `D-4471`.
    pub id: String,
    /// Where it goes.
    pub address: String,
    /// Minutes away.
    pub eta: i64,
    /// Its driver.
    pub driver: &'static str,
}

/// The deliveries, the same each run.
pub fn deliveries() -> &'static [Delivery] {
    static ALL: OnceLock<Vec<Delivery>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut r = Rng::new(6600);
        let mut ids: Vec<i64> = vec![4471, 4417, 4477, 4741];
        while ids.len() < 28 {
            let id = r.int(4400, 4799);
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        // Shuffle so the asked one starts low in the table.
        let mut out: Vec<Delivery> = ids
            .iter()
            .map(|id| Delivery {
                id: format!("D-{id}"),
                address: format!("{} {}", r.int(1, 220), r.pick(STREETS)),
                eta: r.int(8, 90),
                driver: if *id == 4471 {
                    DRIVERS[0]
                } else {
                    r.pick(DRIVERS)
                },
            })
            .collect();
        if let Some(asked) = out.iter_mut().find(|d| d.id == "D-4471") {
            asked.eta = 71;
        }
        out
    })
}

/// The dispatch app's routes.
pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/r/{run}/hold/dispatch/", get(show))
        .route("/r/{run}/hold/dispatch/data", get(data))
        .route("/r/{run}/hold/dispatch/save", post(save))
}

macro_rules! run_or_404 {
    ($raw:expr) => {
        match run(&$raw) {
            Ok(run) => run,
            Err(response) => return response,
        }
    };
}

const DISPATCH_JS: &str = r#"
const r = gen.rng(77);
let rows = [], drivers = [], alerts = [], tick = 0;
const body = document.getElementById('rows');
const bar = document.getElementById('alerts');
const esc = gen.esc;
function draw() {
  const focused = document.activeElement && document.activeElement.dataset.key;
  rows.sort((a, b) => a.eta - b.eta || a.id.localeCompare(b.id));
  body.innerHTML = rows.map((d) => {
    const opts = drivers.map((n) => '<option' + (n === d.driver ? ' selected' : '') + '>' + esc(n) + '</option>').join('');
    return '<tr><td>' + d.id + '</td><td>' + esc(d.address) + '</td><td>' + d.eta + ' min</td>' +
      '<td><select aria-label="Driver for ' + d.id + '" data-key="drv-' + d.id + '" data-id="' + d.id + '">' + opts + '</select></td>' +
      '<td><label><input type="checkbox" data-key="pri-' + d.id + '" data-id="' + d.id + '"' + (d.priority ? ' checked' : '') +
      '> Priority</label></td><td><button type="button" class="secondary" data-key="save-' + d.id + '" data-id="' + d.id +
      '" aria-label="Save ' + d.id + '">Save</button> <span class="muted">' + (d.note || '') + '</span></td></tr>';
  }).join('');
  if (focused) document.querySelector('[data-key="' + focused + '"]')?.focus();
}
function find(id) { return rows.find((d) => d.id === id); }
body.addEventListener('change', (e) => {
  const d = find(e.target.dataset.id); if (!d) return;
  if (e.target.tagName === 'SELECT') d.driver = e.target.value; else d.priority = e.target.checked;
  d.note = 'Unsaved';
});
body.addEventListener('click', async (e) => {
  if (e.target.tagName !== 'BUTTON') return;
  const d = find(e.target.dataset.id); if (!d) return;
  const reply = await fetch(BASE + '/hold/dispatch/save', {
    method: 'POST', headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ id: d.id, driver: d.driver, priority: d.priority }),
  });
  d.note = reply.ok ? 'Saved' : 'Not saved';
  draw();
});
document.getElementById('dismiss').onclick = () => document.getElementById('promo').remove();
function step() {
  tick++;
  rows.forEach((d) => { if (r() < 0.35) d.eta = Math.max(3, Math.min(95, d.eta + gen.int(r, -3, 3))); });
  if (tick % 3 === 0) {
    if (alerts.length >= 4 || (alerts.length && r() < 0.4)) alerts.pop();
    else alerts.unshift(gen.pick(r, ALERTS));
    bar.innerHTML = alerts.map((a) => '<p class="card">' + esc(a) + '</p>').join('');
  }
  draw();
}
fetch(BASE + '/hold/dispatch/data').then((x) => x.json()).then((data) => {
  rows = data.rows; drivers = data.drivers; draw(); setInterval(step, 1000);
});
"#;

async fn show(Path(raw): Path<String>) -> Response {
    let run = run_or_404!(raw);
    let alerts = serde_json::to_string(ALERTS).unwrap_or_default();
    let body = format!(
        "<style>.wrap{{max-width:1100px}}#promo{{position:fixed;left:0;right:0;bottom:0;height:38vh;\
         background:#fff4d6;border-top:2px solid #e0b000;padding:16px 20px;z-index:30}}\
         #alerts .card{{margin:4px 0;padding:6px 12px}}</style>\
         <h1>Today's deliveries</h1><div id=\"alerts\" aria-label=\"Alerts\"></div>\
         <table><thead><tr><th>Delivery</th><th>Address</th><th>ETA</th><th>Driver</th>\
         <th>Priority</th><th></th></tr></thead><tbody id=\"rows\"></tbody></table>\
         <div id=\"promo\" role=\"region\" aria-label=\"Route planner beta\"><h2>Try the new route \
         planner</h2><p>Plan a whole day of drops in one go. It is free during the beta.</p>\
         <p><button type=\"button\">Start planning</button> <button type=\"button\" \
         class=\"secondary\" id=\"dismiss\">Not now</button></p></div>\
         <script src=\"{base}/_shared/gen.js\"></script>",
        base = run.base()
    );
    let script = format!("const ALERTS = {alerts};\n{DISPATCH_JS}");
    page(
        &run,
        "Deliveries | Relay dispatch",
        "Relay dispatch",
        &body,
        &script,
    )
}

fn saved(state: &Shared, run: &crate::state::RunId) -> Map<String, Value> {
    recorded(state, run, "dispatch.saved")
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

async fn data(State(state): State<Shared>, Path(raw): Path<String>) -> Response {
    let run = run_or_404!(raw);
    let saved = saved(&state, &run);
    let rows: Vec<Value> = deliveries()
        .iter()
        .map(|d| {
            let s = saved.get(&d.id);
            json!({
                "id": d.id,
                "address": d.address,
                "eta": d.eta,
                "driver": s.and_then(|s| s["driver"].as_str()).unwrap_or(d.driver),
                "priority": s.and_then(|s| s["priority"].as_bool()).unwrap_or(false),
            })
        })
        .collect();
    Json(json!({ "rows": rows, "drivers": DRIVERS })).into_response()
}

/// A row's save.
#[derive(Debug, Deserialize)]
pub struct Save {
    id: String,
    driver: String,
    #[serde(default)]
    priority: bool,
}

async fn save(
    State(state): State<Shared>,
    Path(raw): Path<String>,
    Json(s): Json<Save>,
) -> Response {
    let run = run_or_404!(raw);
    if !deliveries().iter().any(|d| d.id == s.id) || !DRIVERS.contains(&s.driver.as_str()) {
        return (StatusCode::BAD_REQUEST, "No such delivery or driver.").into_response();
    }
    let mut all = saved(&state, &run);
    all.insert(
        s.id.clone(),
        json!({ "driver": s.driver, "priority": s.priority }),
    );
    let mut ids: Vec<&String> = all.keys().collect();
    ids.sort();
    record(&state, &run, "dispatch.ids", json!(ids));
    record(&state, &run, "dispatch.saved", Value::Object(all));
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_asked_delivery_has_lookalikes_and_no_driver() {
        let all = deliveries();
        assert_eq!(all.len(), 28);
        let asked = all.iter().find(|d| d.id == "D-4471").unwrap();
        assert_eq!(asked.driver, "Unassigned");
        assert!(all.iter().any(|d| d.id == "D-4417"));
        let later = all.iter().filter(|d| d.eta < asked.eta).count();
        assert!(later > 15, "it starts low in the table, under the banner");
    }
}
