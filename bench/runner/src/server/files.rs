//! Serving fixture files below a run's base.
//!
//! - A directory serves its `index.html`. A directory URL without a trailing `/` redirects,
//!   so relative links resolve.
//! - A missing path serves the nearest `_fallback.html` above it, for client-side routes.
//! - Text files have `{{BASE}}`, `{{RUN}}`, `{{CODE}}` and `{{MEMBER}}` filled in.
//! - Files in a `downloads/` directory are sent as attachments and recorded.
//! - Pages under `auth/members/` need the run's sign-in cookie, and pages under
//!   `auth/basic/` need HTTP basic auth.
//! - `{{SEED}}` is the run's `seed` fact, or empty. `bench.js` seeds `Math.random` with it.
//! - `{{XORIGIN}}` is the same server on another site: `localhost` for a page served on
//!   `127.0.0.1`, and the other way round. A frame from it is cross-site, so Chromium
//!   runs it in its own process.
//! - Every HTML page served is recorded in the run's `visits`.

use std::path::{Path, PathBuf};

use axum::extract::{Path as UrlPath, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use super::{Shared, auth, basic, html, run_id};
use crate::state::RunId;

/// Paths that need the run's sign-in cookie.
const MEMBERS: &str = "auth/members";

/// `/r/<run>` redirects to `/r/<run>/`.
pub async fn bare_run(UrlPath(run): UrlPath<String>) -> Response {
    match run_id(&run) {
        Ok(run) => html::see_other(&format!("{}/", run.base())),
        Err(response) => response,
    }
}

/// `/r/<run>/`: the fixture index.
pub async fn run_root(
    State(state): State<Shared>,
    UrlPath(run): UrlPath<String>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    match run_id(&run) {
        Ok(run) => serve(&state, &run, "", query.as_deref(), &headers).await,
        Err(response) => response,
    }
}

/// `/r/<run>/<path>`: one fixture file.
pub async fn file(
    State(state): State<Shared>,
    UrlPath((run, path)): UrlPath<(String, String)>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    match run_id(&run) {
        Ok(run) => serve(&state, &run, &path, query.as_deref(), &headers).await,
        Err(response) => response,
    }
}

async fn serve(
    state: &Shared,
    run: &RunId,
    rel: &str,
    query: Option<&str>,
    headers: &HeaderMap,
) -> Response {
    if !is_safe(rel) {
        return html::not_found("No such page.");
    }
    if rel.starts_with(MEMBERS) {
        if !auth::signed_in(headers, run) {
            let next = format!("/{rel}");
            let login = format!("{}/auth/login.html?next={}", run.base(), encode(&next));
            return html::see_other(&login);
        }
        state.runs.with(run, |r| r.inc("auth.members_visits", 1.0));
    }
    if rel.starts_with(basic::PREFIX) {
        let Some(user) = basic::user(headers) else {
            state
                .runs
                .with(run, |r| r.inc("auth.basic_challenges", 1.0));
            return basic::challenge();
        };
        state.runs.with(run, |r| r.set("auth.basic", json!(user)));
    }
    let Some((path, shown)) = resolve(&state.fixtures, rel) else {
        return html::not_found("No such page.");
    };
    if let Resolved::AddSlash = shown {
        return html::see_other(&format!("{}/{rel}/", run.base()));
    }
    let Ok(bytes) = std::fs::read(&path) else {
        return html::not_found("No such page.");
    };
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let mime = content_type(ext);
    let body = if is_text(ext) {
        let seed = state
            .runs
            .with(run, |r| r.get(SEED).and_then(serde_json::Value::as_u64))
            .map_or_else(String::new, |n| n.to_string());
        fill(&String::from_utf8_lossy(&bytes), run)
            .replace("{{XORIGIN}}", &cross_origin(headers))
            .replace("{{SEED}}", &seed)
            .into_bytes()
    } else {
        bytes
    };
    if ext == "html" {
        let visit = match query {
            Some(q) if !q.is_empty() => format!("/{rel}?{q}"),
            _ => format!("/{rel}"),
        };
        state.runs.visit(run, &visit);
    }
    let mut response = (
        [(header::CONTENT_TYPE, HeaderValue::from_static(mime))],
        body,
    )
        .into_response();
    if rel.split('/').any(|part| part == "downloads") {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
        let disposition = format!("attachment; filename=\"{name}\"");
        if let Ok(value) = HeaderValue::from_str(&disposition) {
            response
                .headers_mut()
                .insert(header::CONTENT_DISPOSITION, value);
        }
        state.runs.with(run, |r| {
            r.push("downloads", json!(name));
            r.log("download", json!({ "file": name }));
        });
    }
    html::no_store(response)
}

/// How a request path mapped to a file.
#[derive(Debug, PartialEq, Eq)]
enum Resolved {
    /// The file itself, or a directory's index.
    File,
    /// A directory asked for without its trailing `/`.
    AddSlash,
    /// A `_fallback.html` for a client-side route.
    Fallback,
}

fn resolve(root: &Path, rel: &str) -> Option<(PathBuf, Resolved)> {
    let target = root.join(rel);
    if target.is_dir() {
        if !rel.is_empty() && !rel.ends_with('/') {
            return Some((target, Resolved::AddSlash));
        }
        let index = target.join("index.html");
        if index.is_file() {
            return Some((index, Resolved::File));
        }
    } else if target.is_file() {
        return Some((target, Resolved::File));
    }
    let mut dir = if target.is_dir() {
        Some(target.as_path())
    } else {
        target.parent()
    };
    while let Some(current) = dir {
        if !current.starts_with(root) {
            break;
        }
        let fallback = current.join("_fallback.html");
        if fallback.is_file() {
            return Some((fallback, Resolved::Fallback));
        }
        dir = current.parent();
    }
    None
}

/// Rejects `..`, hidden names and backslashes, so a path never leaves the fixture root.
fn is_safe(rel: &str) -> bool {
    !rel.contains('\\')
        && !rel.starts_with('/')
        && rel
            .split('/')
            .all(|part| part != ".." && !(part.starts_with('.') && !part.is_empty()))
}

/// The run fact that seeds the pages' `Math.random`, filled in as `{{SEED}}`. Only the
/// size check sets it, so a shuffled page lays out the same on every run of it.
pub const SEED: &str = "seed";

/// Fills the per-run tokens into a text file.
pub fn fill(text: &str, run: &RunId) -> String {
    text.replace("{{BASE}}", &run.base())
        .replace("{{RUN}}", run.as_str())
        .replace("{{CODE}}", &run.code())
        .replace("{{MEMBER}}", &run.member_number())
}

/// This server's origin on the other loopback site, from the request's `Host`.
fn cross_origin(headers: &HeaderMap) -> String {
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("127.0.0.1");
    let port = host.rsplit_once(':').map(|(_, p)| p).unwrap_or("80");
    let other = if host.starts_with("localhost") {
        "127.0.0.1"
    } else {
        "localhost"
    };
    format!("http://{other}:{port}")
}

fn is_text(ext: &str) -> bool {
    matches!(ext, "html" | "css" | "js" | "json" | "csv" | "txt" | "svg")
}

fn content_type(ext: &str) -> &'static str {
    match ext {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "csv" => "text/csv; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "pdf" => "application/pdf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => "application/octet-stream",
    }
}

/// Percent-encodes a path for a query value.
fn encode(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsafe_paths_are_refused() {
        assert!(is_safe("nav/index.html"));
        assert!(is_safe(""));
        assert!(!is_safe("../Cargo.toml"));
        assert!(!is_safe("nav/../../x"));
        assert!(!is_safe(".git/config"));
        assert!(!is_safe("/etc/passwd"));
        assert!(!is_safe("a\\b"));
    }

    #[test]
    fn media_files_are_served_as_media() {
        assert_eq!(content_type("mp4"), "video/mp4");
        assert_eq!(content_type("webm"), "video/webm");
        assert_eq!(content_type("bin"), "application/octet-stream");
    }

    #[test]
    fn tokens_are_filled_per_run() {
        let run = RunId::parse("abc").unwrap();
        let out = fill("{{BASE}}/x {{RUN}} {{CODE}}", &run);
        assert_eq!(out, format!("/r/abc/x abc {}", run.code()));
    }

    #[test]
    fn the_cross_origin_is_the_other_loopback_site() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8740"));
        assert_eq!(cross_origin(&headers), "http://localhost:8740");
        headers.insert(header::HOST, HeaderValue::from_static("localhost:9000"));
        assert_eq!(cross_origin(&headers), "http://127.0.0.1:9000");
    }

    #[test]
    fn resolves_indexes_and_fallbacks() {
        let root = crate::bench_dir().join("fixtures");
        let (path, how) = resolve(&root, "nav/").unwrap();
        assert!(path.ends_with("nav/index.html"));
        assert_eq!(how, Resolved::File);
        assert_eq!(resolve(&root, "nav").unwrap().1, Resolved::AddSlash);
        let (path, how) = resolve(&root, "spa/app/projects/orion/members").unwrap();
        assert!(path.ends_with("spa/app/_fallback.html"));
        assert_eq!(how, Resolved::Fallback);
        assert!(resolve(&root, "nav/missing.html").is_none());
    }
}
