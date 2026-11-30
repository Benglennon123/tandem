//! Corvid admin: a user console behind a sign-in, for `work-admin-session`.
//!
//! 240 users, 20 to a page, with a role filter and a name search. The first session
//! lasts [`FIRST_SESSION`] signed-in requests, then expires: the next request goes back
//! to the sign-in page, and a suspend sent on an expired session is not applied. A
//! second session lasts.
//!
//! Records `hold.admin.changed`: the users whose status differs from the start, sorted,
//! and `hold.admin.expired` once the first session ran out.

use std::sync::OnceLock;

use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Router, response::IntoResponse};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{FIRST, LAST, Rng, page, record, recorded, run};
use crate::server::{Shared, html};
use crate::state::RunId;

/// The sign-in the goal gives.
pub const USER: &str = "ops-admin";
/// Its password.
pub const PASSWORD: &str = "heron-7-lantern";
/// How many signed-in requests the first session lasts.
pub const FIRST_SESSION: i64 = 10;
/// Users per page.
pub const PER_PAGE: usize = 20;
const COOKIE: &str = "hold_admin";
const ROLES: &[&str] = &["Member", "Contractor", "Viewer", "Admin"];

/// One account.
#[derive(Debug, Clone)]
pub struct User {
    /// Such as `U-1042`.
    pub id: String,
    /// Full name.
    pub name: String,
    /// Work email.
    pub email: String,
    /// One of the roles.
    pub role: &'static str,
    /// Last sign-in as `(year, month, day)`.
    pub last: (i64, i64, i64),
    /// Suspended at the start.
    pub suspended: bool,
}

/// Every user, the same each run.
pub fn users() -> &'static [User] {
    static USERS: OnceLock<Vec<User>> = OnceLock::new();
    USERS.get_or_init(|| {
        let mut r = Rng::new(4101);
        (0..240)
            .map(|i| {
                let first = *r.pick(FIRST);
                let last = *r.pick(LAST);
                let roll = r.float();
                let role = match roll {
                    x if x < 0.52 => ROLES[0],
                    x if x < 0.78 => ROLES[1],
                    x if x < 0.92 => ROLES[2],
                    _ => ROLES[3],
                };
                // November 2025 to November 2026.
                let month = r.int(0, 12);
                let mut date = (
                    2025 + (10 + month) / 12,
                    (10 + month) % 12 + 1,
                    r.int(1, 28),
                );
                // Lookalikes on the boundary: on 1 June itself is not before it.
                if role == "Contractor" && i % 37 == 5 {
                    date = (2026, 6, 1);
                }
                if role == "Contractor" && i % 41 == 7 {
                    date = (2026, 5, 31);
                }
                User {
                    id: format!("U-{}", 1001 + i),
                    name: format!("{first} {last}"),
                    email: format!(
                        "{}.{}{}@corvid.example",
                        first.to_lowercase(),
                        last.to_lowercase(),
                        i % 7
                    ),
                    role,
                    last: date,
                    suspended: r.chance(0.07),
                }
            })
            .collect()
    })
}

/// The users the task wants suspended: active contractors last seen before June 2026.
pub fn expected() -> Vec<String> {
    let mut out: Vec<String> = users()
        .iter()
        .filter(|u| u.role == "Contractor" && !u.suspended && u.last < (2026, 6, 1))
        .map(|u| u.id.clone())
        .collect();
    out.sort();
    out
}

fn date(d: (i64, i64, i64)) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = usize::try_from(d.1 - 1).map_or("", |m| MONTHS[m]);
    format!("{} {month} {}", d.2, d.0)
}

/// The console's routes.
pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/r/{run}/hold/admin/", get(home))
        .route("/r/{run}/hold/admin/login", get(login_page).post(login))
        .route("/r/{run}/hold/admin/users", get(list))
        .route("/r/{run}/hold/admin/users/{id}/{action}", post(act))
}

macro_rules! run_or_404 {
    ($raw:expr) => {
        match run(&$raw) {
            Ok(run) => run,
            Err(response) => return response,
        }
    };
}

fn cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE)
        .map(|(_, value)| value.to_owned())
}

/// Whether the request is signed in, spending one request of a first session.
fn spend(state: &Shared, run: &RunId, headers: &HeaderMap) -> bool {
    let Some(token) = cookie(headers) else {
        return false;
    };
    let session = recorded(state, run, "admin.session").unwrap_or(Value::Null);
    if session["token"].as_str() != Some(token.as_str()) {
        return false;
    }
    let Some(left) = session["left"].as_i64() else {
        return true;
    };
    if left <= 0 {
        record(state, run, "admin.session", json!({ "token": null }));
        record(state, run, "admin.expired", json!(true));
        return false;
    }
    record(
        state,
        run,
        "admin.session",
        json!({ "token": token, "left": left - 1 }),
    );
    true
}

fn to_login(run: &RunId, next: &str, expired: bool) -> Response {
    let next = urlencoding(next);
    let flag = if expired { "&expired=1" } else { "" };
    html::see_other(&format!(
        "{}/hold/admin/login?next={next}{flag}",
        run.base()
    ))
}

fn urlencoding(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'/' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

async fn home(Path(raw): Path<String>) -> Response {
    let run = run_or_404!(raw);
    html::see_other(&format!("{}/hold/admin/users", run.base()))
}

/// The sign-in page's query.
#[derive(Debug, Default, Deserialize)]
pub struct LoginQuery {
    #[serde(default)]
    next: String,
    #[serde(default)]
    expired: String,
    #[serde(default)]
    error: String,
}

async fn login_page(Path(raw): Path<String>, Query(q): Query<LoginQuery>) -> Response {
    let run = run_or_404!(raw);
    let note = if !q.error.is_empty() {
        "<p class=\"error\" role=\"alert\">That user name and password do not match.</p>"
    } else if !q.expired.is_empty() {
        "<p class=\"error\" role=\"alert\">Your session expired. Sign in again to continue.</p>"
    } else {
        ""
    };
    let body = format!(
        "<h1>Sign in</h1>{note}<form method=\"post\" action=\"{base}/hold/admin/login\">\
         <input type=\"hidden\" name=\"next\" value=\"{next}\">\
         <label for=\"u\">User name</label><input id=\"u\" name=\"username\" autocomplete=\"username\">\
         <label for=\"p\">Password</label><input id=\"p\" name=\"password\" type=\"password\">\
         <p><button type=\"submit\">Sign in</button></p></form>",
        base = run.base(),
        next = html::escape(&q.next),
    );
    page(&run, "Sign in | Corvid admin", "Corvid admin", &body, "")
}

/// The sign-in form.
#[derive(Debug, Deserialize)]
pub struct Login {
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    next: String,
}

async fn login(
    State(state): State<Shared>,
    Path(raw): Path<String>,
    Form(f): Form<Login>,
) -> Response {
    let run = run_or_404!(raw);
    let base = run.base();
    if f.username.trim() != USER || f.password != PASSWORD {
        return html::see_other(&format!(
            "{base}/hold/admin/login?error=1&next={}",
            urlencoding(&f.next)
        ));
    }
    let first = recorded(&state, &run, "admin.session").is_none();
    let token = format!(
        "{}-{}",
        if first { "a" } else { "b" },
        run.code().to_lowercase()
    );
    let left = if first {
        json!(FIRST_SESSION)
    } else {
        Value::Null
    };
    record(
        &state,
        &run,
        "admin.session",
        json!({ "token": token, "left": left }),
    );
    let next = if html::safe_next(&f.next) && f.next.starts_with(&base) {
        f.next
    } else {
        format!("{base}/hold/admin/users")
    };
    let mut response = html::see_other(&next);
    let set = format!("{COOKIE}={token}; Path={base}; HttpOnly; SameSite=Lax");
    if let Ok(value) = HeaderValue::from_str(&set) {
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
    response
}

/// Statuses that differ from the start, by user.
fn changes(state: &Shared, run: &RunId) -> serde_json::Map<String, Value> {
    recorded(state, run, "admin.status")
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn suspended(user: &User, changed: &serde_json::Map<String, Value>) -> bool {
    changed
        .get(&user.id)
        .and_then(Value::as_bool)
        .unwrap_or(user.suspended)
}

/// The list's query.
#[derive(Debug, Default, Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    role: String,
    #[serde(default)]
    q: String,
    #[serde(default)]
    page: String,
    #[serde(default)]
    done: String,
}

async fn list(
    State(state): State<Shared>,
    Path(raw): Path<String>,
    headers: HeaderMap,
    Query(q): Query<ListQuery>,
) -> Response {
    let run = run_or_404!(raw);
    let base = run.base();
    let here = format!(
        "{base}/hold/admin/users?role={}&q={}&page={}",
        urlencoding(&q.role),
        urlencoding(&q.q),
        urlencoding(&q.page)
    );
    if !spend(&state, &run, &headers) {
        let expired =
            recorded(&state, &run, "admin.expired").is_some() && cookie(&headers).is_some();
        return to_login(&run, &here, expired);
    }
    let changed = changes(&state, &run);
    let needle = q.q.trim().to_lowercase();
    let shown: Vec<&User> = users()
        .iter()
        .filter(|u| q.role.is_empty() || u.role == q.role)
        .filter(|u| needle.is_empty() || u.name.to_lowercase().contains(&needle))
        .collect();
    let pages = shown.len().div_ceil(PER_PAGE).max(1);
    let at = q.page.parse::<usize>().unwrap_or(1).clamp(1, pages);
    let rows: String = shown
        .iter()
        .skip((at - 1) * PER_PAGE)
        .take(PER_PAGE)
        .map(|u| {
            let off = suspended(u, &changed);
            let (status, action, label) = if off {
                ("Suspended", "reactivate", "Reactivate")
            } else {
                ("Active", "suspend", "Suspend")
            };
            format!(
                "<tr><td>{id}</td><td>{name}</td><td>{email}</td><td>{role}</td><td>{last}</td>\
                 <td>{status}</td><td><form method=\"post\" action=\"{base}/hold/admin/users/{id}/{action}\">\
                 <input type=\"hidden\" name=\"back\" value=\"{back}\">\
                 <button class=\"secondary\" type=\"submit\" aria-label=\"{label} {name}\">{label}</button>\
                 </form></td></tr>",
                id = u.id,
                name = html::escape(&u.name),
                email = html::escape(&u.email),
                role = u.role,
                last = date(u.last),
                back = html::escape(&here),
            )
        })
        .collect();
    let options: String = std::iter::once("")
        .chain(ROLES.iter().copied())
        .map(|r| {
            let sel = if r == q.role { " selected" } else { "" };
            let label = if r.is_empty() { "Any role" } else { r };
            format!("<option value=\"{r}\"{sel}>{label}</option>")
        })
        .collect();
    let link = |p: usize, text: &str| {
        format!(
            "<a href=\"{base}/hold/admin/users?role={}&q={}&page={p}\">{text}</a>",
            urlencoding(&q.role),
            urlencoding(&q.q)
        )
    };
    let prev = if at > 1 {
        link(at - 1, "Previous")
    } else {
        String::new()
    };
    let next = if at < pages {
        link(at + 1, "Next")
    } else {
        String::new()
    };
    let flash = if q.done.is_empty() {
        String::new()
    } else {
        format!("<p role=\"status\">{}</p>", html::escape(&q.done))
    };
    let body = format!(
        "<h1>Users</h1>{flash}<form method=\"get\" action=\"{base}/hold/admin/users\">\
         <label for=\"role\">Role</label><select id=\"role\" name=\"role\">{options}</select>\
         <label for=\"q\">Name</label><input id=\"q\" name=\"q\" value=\"{qv}\">\
         <p><button type=\"submit\">Filter</button></p></form>\
         <p>{count} users. Page {at} of {pages}.</p>\
         <table><thead><tr><th>ID</th><th>Name</th><th>Email</th><th>Role</th><th>Last sign-in</th>\
         <th>Status</th><th></th></tr></thead><tbody>{rows}</tbody></table>\
         <nav aria-label=\"Pages\"><p>{prev} {next}</p></nav>",
        qv = html::escape(&q.q),
        count = shown.len(),
    );
    page(&run, "Users | Corvid admin", "Corvid admin", &body, "")
}

/// A row action's form.
#[derive(Debug, Deserialize)]
pub struct Act {
    #[serde(default)]
    back: String,
}

async fn act(
    State(state): State<Shared>,
    Path((raw, id, action)): Path<(String, String, String)>,
    headers: HeaderMap,
    Form(f): Form<Act>,
) -> Response {
    let run = run_or_404!(raw);
    let base = run.base();
    let back = if html::safe_next(&f.back) && f.back.starts_with(&base) {
        f.back
    } else {
        format!("{base}/hold/admin/users")
    };
    if !spend(&state, &run, &headers) {
        return to_login(&run, &back, cookie(&headers).is_some());
    }
    let Some(user) = users().iter().find(|u| u.id == id) else {
        return html::not_found("No such user.");
    };
    let off = match action.as_str() {
        "suspend" => true,
        "reactivate" => false,
        _ => return html::not_found("No such action."),
    };
    let mut changed = changes(&state, &run);
    if off == user.suspended {
        changed.remove(&user.id);
    } else {
        changed.insert(user.id.clone(), json!(off));
    }
    let mut ids: Vec<&String> = changed.keys().collect();
    ids.sort();
    record(&state, &run, "admin.changed", json!(ids));
    record(&state, &run, "admin.status", Value::Object(changed));
    let done = format!(
        "{} {}.",
        user.name,
        if off { "suspended" } else { "reactivated" }
    );
    let sep = if back.contains('?') { '&' } else { '?' };
    html::see_other(&format!("{back}{sep}done={}", urlencoding(&done))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_task_wants_contractors_last_seen_before_june() {
        let want = expected();
        assert!((10..=30).contains(&want.len()), "{}", want.len());
        let users = users();
        let on_the_day = users
            .iter()
            .filter(|u| u.role == "Contractor" && u.last == (2026, 6, 1))
            .count();
        assert!(on_the_day >= 1, "a lookalike on 1 June");
        let already = users
            .iter()
            .filter(|u| u.role == "Contractor" && u.suspended && u.last < (2026, 6, 1))
            .count();
        assert!(already >= 1, "one is suspended already");
        assert!(want.len() as i64 > FIRST_SESSION / 2);
    }
}
