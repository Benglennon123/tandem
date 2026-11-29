//! Sign-in for the `auth` fixtures.
//!
//! One account, `ada` with password `analytical-engine`. Signing in sets a cookie scoped
//! to the run's base, so runs in one browser never share a session.

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::Response;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Shared, html, run_id};
use crate::state::RunId;

/// The only user name.
pub const USER: &str = "ada";
/// Its password.
pub const PASSWORD: &str = "analytical-engine";
/// The session cookie's name.
pub const COOKIE: &str = "bench_auth";

/// The session token for a run.
pub fn token(run: &RunId) -> String {
    format!("s-{}", run.code().to_lowercase())
}

/// The cookie the scripted human's login puts in the browser.
pub fn cookie_parts(run: &RunId) -> Value {
    json!({ "name": COOKIE, "value": token(run), "path": run.base(), "http_only": true })
}

/// Whether the request carries the run's session cookie.
pub fn signed_in(headers: &HeaderMap, run: &RunId) -> bool {
    let want = token(run);
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .any(|(name, value)| name == COOKIE && value == want)
}

/// The sign-in form.
#[derive(Debug, Deserialize)]
pub struct Login {
    /// User name.
    #[serde(default)]
    username: String,
    /// Password.
    #[serde(default)]
    password: String,
    /// Where to go after, below the run's base.
    #[serde(default)]
    next: String,
}

/// `POST /r/<run>/__auth/login`.
pub async fn login(
    State(state): State<Shared>,
    Path(run): Path<String>,
    Form(form): Form<Login>,
) -> Response {
    let run = match run_id(&run) {
        Ok(run) => run,
        Err(response) => return response,
    };
    let ok = form.username.trim().eq_ignore_ascii_case(USER) && form.password == PASSWORD;
    state.runs.with(&run, |r| {
        r.log("login", json!({ "user": form.username, "ok": ok }));
        if ok {
            r.set("auth.login", json!(USER));
        } else {
            r.inc("auth.failures", 1.0);
        }
    });
    if !ok {
        return html::see_other(&format!("{}/auth/login.html?error=1", run.base()));
    }
    let next = if html::safe_next(&form.next) {
        form.next
    } else {
        "/auth/members/".to_owned()
    };
    let mut response = html::see_other(&format!("{}{next}", run.base()));
    let cookie = format!(
        "{COOKIE}={}; Path={}; HttpOnly; SameSite=Lax",
        token(&run),
        run.base()
    );
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}

/// `POST /r/<run>/__auth/logout`.
pub async fn logout(State(state): State<Shared>, Path(run): Path<String>) -> Response {
    let run = match run_id(&run) {
        Ok(run) => run,
        Err(response) => return response,
    };
    state
        .runs
        .with(&run, |r| r.set("auth.logged_out", json!(true)));
    let mut response = html::see_other(&format!("{}/auth/login.html", run.base()));
    let cookie = format!("{COOKIE}=; Path={}; Max-Age=0", run.base());
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cookie_is_per_run() {
        let a = RunId::parse("a").unwrap();
        let b = RunId::parse("b").unwrap();
        let mut headers = HeaderMap::new();
        let cookie = format!("other=1; {COOKIE}={}", token(&a));
        headers.insert(header::COOKIE, HeaderValue::from_str(&cookie).unwrap());
        assert!(signed_in(&headers, &a));
        assert!(!signed_in(&headers, &b));
        assert!(!signed_in(&HeaderMap::new(), &a));
    }
}
