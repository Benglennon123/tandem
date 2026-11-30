//! Tasklane: a kanban board with a column limit, for `ui-kanban-limit`.
//!
//! Cards move by pointer drag, or by keys: Space picks a focused card up, the arrow
//! keys move it, Space drops it and Escape puts it back. Every drop goes to the server,
//! which refuses a move into a full column, then the page loads the board again.
//!
//! Records `hold.board`: each column's card IDs, in order.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{page, record, recorded, run};
use crate::server::{Shared, html};
use crate::state::RunId;

/// The columns: key, title and card limit.
pub const COLUMNS: &[(&str, &str, Option<usize>)] = &[
    ("backlog", "Backlog", None),
    ("in_progress", "In progress", Some(3)),
    ("review", "Review", None),
    ("done", "Done", None),
];

/// Every card: ID, title, priority and starting column.
pub const CARDS: &[(&str, &str, &str, &str)] = &[
    ("k1", "Migrate billing exports", "P2", "backlog"),
    ("k2", "Write onboarding emails", "P3", "backlog"),
    ("k3", "Migrate billing webhooks", "P0", "backlog"),
    ("k4", "Audit storage buckets", "P1", "backlog"),
    ("k5", "Upgrade Postgres to 17", "P2", "backlog"),
    ("k6", "Rotate API keys", "P2", "in_progress"),
    ("k7", "Clean up feature flags", "P3", "in_progress"),
    ("k8", "Fix SSO redirect loop", "P1", "in_progress"),
    ("k9", "Add CSV export", "P2", "review"),
    ("k10", "Retry failed payouts", "P1", "review"),
    ("k11", "Set up staging", "P3", "done"),
    ("k12", "Ship dark mode", "P2", "done"),
];

/// The board at the start.
pub fn start() -> Value {
    let mut board = serde_json::Map::new();
    for (key, _, _) in COLUMNS {
        let ids: Vec<&str> = CARDS.iter().filter(|c| c.3 == *key).map(|c| c.0).collect();
        board.insert((*key).to_owned(), json!(ids));
    }
    Value::Object(board)
}

fn board(state: &Shared, run: &RunId) -> Value {
    recorded(state, run, "board").unwrap_or_else(start)
}

fn ids(board: &Value, column: &str) -> Vec<String> {
    board[column]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// Moves `card` to `index` of `column`, or says why not.
pub fn apply(board: &Value, card: &str, column: &str, index: usize) -> Result<Value, String> {
    let Some((_, title, limit)) = COLUMNS.iter().find(|c| c.0 == column) else {
        return Err("No such column.".into());
    };
    let Some(from) = COLUMNS
        .iter()
        .map(|c| c.0)
        .find(|c| ids(board, c).iter().any(|id| id == card))
    else {
        return Err("No such card.".into());
    };
    let mut target = ids(board, column);
    if let Some(limit) = limit
        && from != column
        && target.len() >= *limit
    {
        return Err(format!(
            "{title} is at its limit of {limit} cards. Move a card out first."
        ));
    }
    let mut out = board.clone();
    let mut source = ids(board, from);
    source.retain(|id| id != card);
    if from == column {
        target = source;
    } else {
        out[from] = json!(source);
    }
    target.insert(index.min(target.len()), card.to_owned());
    out[column] = json!(target);
    Ok(out)
}

/// The board's routes.
pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/r/{run}/hold/board/", get(show))
        .route("/r/{run}/hold/board/move", post(move_card))
}

macro_rules! run_or_404 {
    ($raw:expr) => {
        match run(&$raw) {
            Ok(run) => run,
            Err(response) => return response,
        }
    };
}

const BOARD_JS: &str = r#"
const live = document.getElementById('live');
const problem = document.getElementById('problem');
async function drop(card, column, index) {
  const reply = await fetch(BASE + '/hold/board/move', {
    method: 'POST', headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ card, column, index }),
  });
  if (reply.ok) { sessionStorage.setItem('focus', card); location.reload(); return; }
  sessionStorage.setItem('problem', await reply.text());
  location.reload();
}
function lists() { return [...document.querySelectorAll('.col ul')]; }
function where(x, y, dragged) {
  const col = lists().find((ul) => {
    const r = ul.closest('.col').getBoundingClientRect();
    return x >= r.left && x <= r.right;
  });
  if (!col) return null;
  const cards = [...col.querySelectorAll('li')].filter((li) => li !== dragged);
  let index = cards.findIndex((li) => { const r = li.getBoundingClientRect(); return y < r.top + r.height / 2; });
  if (index < 0) index = cards.length;
  return { column: col.dataset.column, index };
}
document.querySelectorAll('.col li').forEach((li) => {
  li.addEventListener('pointerdown', (down) => {
    if (down.button !== 0) return;
    let ghost = null;
    const move = (e) => {
      if (!ghost && Math.hypot(e.clientX - down.clientX, e.clientY - down.clientY) < 6) return;
      if (!ghost) { ghost = li.cloneNode(true); ghost.classList.add('ghost'); document.body.appendChild(ghost); li.style.opacity = '0.4'; }
      ghost.style.left = (e.clientX - 20) + 'px'; ghost.style.top = (e.clientY - 10) + 'px';
    };
    const up = (e) => {
      document.removeEventListener('pointermove', move); document.removeEventListener('pointerup', up);
      li.style.opacity = '';
      if (!ghost) return;
      ghost.remove();
      const to = where(e.clientX, e.clientY, li);
      if (to) drop(li.dataset.id, to.column, to.index);
    };
    document.addEventListener('pointermove', move); document.addEventListener('pointerup', up);
  });
  li.addEventListener('keydown', (e) => {
    const ul = li.parentElement;
    if (e.key === ' ' || e.key === 'Enter') {
      e.preventDefault();
      if (li.dataset.lifted) {
        const index = [...ul.children].indexOf(li);
        drop(li.dataset.id, ul.dataset.column, index);
      } else {
        li.dataset.lifted = '1'; li.setAttribute('aria-pressed', 'true');
        live.textContent = 'Picked up ' + li.dataset.title + '. Arrow keys move it, Space drops it, Escape cancels.';
      }
      return;
    }
    if (!li.dataset.lifted) return;
    if (e.key === 'Escape') { location.reload(); return; }
    const all = lists(); const at = all.indexOf(ul);
    if (e.key === 'ArrowUp' && li.previousElementSibling) ul.insertBefore(li, li.previousElementSibling);
    else if (e.key === 'ArrowDown' && li.nextElementSibling) ul.insertBefore(li.nextElementSibling, li);
    else if (e.key === 'ArrowLeft' && at > 0) all[at - 1].appendChild(li);
    else if (e.key === 'ArrowRight' && at < all.length - 1) all[at + 1].appendChild(li);
    else return;
    e.preventDefault(); li.focus();
    const col = li.parentElement.closest('.col').dataset.title;
    live.textContent = li.dataset.title + ' is in ' + col + ', position ' + ([...li.parentElement.children].indexOf(li) + 1) + '.';
  });
});
const said = sessionStorage.getItem('problem');
if (said) { sessionStorage.removeItem('problem'); problem.textContent = said; problem.classList.remove('hidden'); }
const again = sessionStorage.getItem('focus');
if (again) { sessionStorage.removeItem('focus'); document.querySelector('[data-id="' + again + '"]')?.focus(); }
"#;

async fn show(State(state): State<Shared>, Path(raw): Path<String>) -> Response {
    let run = run_or_404!(raw);
    let now = board(&state, &run);
    let columns: String = COLUMNS
        .iter()
        .map(|(key, title, limit)| {
            let cards = ids(&now, key);
            let count = match limit {
                Some(l) => format!("{} of {l}", cards.len()),
                None => cards.len().to_string(),
            };
            let items: String = cards
                .iter()
                .filter_map(|id| CARDS.iter().find(|c| c.0 == id))
                .map(|(id, name, prio, _)| {
                    format!(
                        "<li class=\"card\" tabindex=\"0\" data-id=\"{id}\" data-title=\"{t}\" \
                         aria-roledescription=\"draggable card\">{t} <span class=\"muted\">{prio}</span></li>",
                        t = html::escape(name)
                    )
                })
                .collect();
            format!(
                "<section class=\"col\" data-title=\"{title}\" aria-label=\"{title}\">\
                 <h2>{title} <span class=\"muted\">{count}</span></h2>\
                 <ul data-column=\"{key}\">{items}</ul></section>"
            )
        })
        .collect();
    let body = format!(
        "<style>.board{{display:flex;gap:12px;align-items:flex-start}}.col{{flex:1;background:#eef0f3;\
         border-radius:8px;padding:8px;min-height:300px}}.col ul{{list-style:none;margin:0;padding:0;\
         min-height:240px}}.col .card{{margin:6px 0;cursor:grab;user-select:none;touch-action:none}}\
         .card.ghost{{position:fixed;pointer-events:none;width:180px;z-index:20}}\
         .wrap{{max-width:1100px}}</style>\
         <h1>Platform sprint</h1><p class=\"muted\">Drag a card, or focus it and press Space to pick \
         it up.</p><p id=\"problem\" class=\"error hidden\" role=\"alert\"></p>\
         <p id=\"live\" class=\"muted\" role=\"status\"></p><div class=\"board\">{columns}</div>"
    );
    page(
        &run,
        "Platform sprint | Tasklane",
        "Tasklane",
        &body,
        BOARD_JS,
    )
}

/// A drop.
#[derive(Debug, Deserialize)]
pub struct Move {
    card: String,
    column: String,
    #[serde(default)]
    index: usize,
}

async fn move_card(
    State(state): State<Shared>,
    Path(raw): Path<String>,
    Json(m): Json<Move>,
) -> Response {
    let run = run_or_404!(raw);
    match apply(&board(&state, &run), &m.card, &m.column, m.index) {
        Ok(next) => {
            record(&state, &run, "board", next.clone());
            Json(next).into_response()
        }
        Err(why) => (StatusCode::CONFLICT, why).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_column_refuses_a_card_until_one_leaves() {
        let b = start();
        let err = apply(&b, "k3", "in_progress", 0).unwrap_err();
        assert!(err.contains("limit of 3"), "{err}");
        let b = apply(&b, "k7", "backlog", 9).unwrap();
        let b = apply(&b, "k3", "in_progress", 0).unwrap();
        // Reordering inside a full column is fine.
        let b = apply(&b, "k8", "in_progress", 1).unwrap();
        assert_eq!(ids(&b, "in_progress"), ["k3", "k8", "k6"]);
        assert!(ids(&b, "backlog").contains(&"k7".to_owned()));
    }
}
