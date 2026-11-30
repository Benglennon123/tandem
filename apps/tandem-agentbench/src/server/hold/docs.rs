//! Quarry docs: a configuration reference in three versions, for `read-docs-versions`.
//!
//! Search ranks pages by how often they are linked, so older versions come first. An
//! old version's pages say so in a banner. The current reference gives a setting's
//! default but sends you to the release notes for when it changed, and the release
//! notes are one long page of releases with lookalike entries.

use std::sync::OnceLock;

use axum::Router;
use axum::extract::{Path, Query};
use axum::response::Response;
use axum::routing::get;
use serde::Deserialize;

use super::{Rng, page, run};
use crate::server::html;

/// The current version.
pub const CURRENT: u32 = 4;
/// The versions, newest first.
pub const VERSIONS: &[u32] = &[4, 3, 2];
/// The setting the task asks about.
pub const ASKED: &str = "pool.max_idle_ms";
/// Its default in each version, newest first.
pub const ASKED_DEFAULTS: &[(u32, &str)] = &[(4, "60000"), (3, "30000"), (2, "10000")];
/// The release that changed it.
pub const CHANGED_IN: &str = "4.2.0";

const SECTIONS: &[(&str, &str)] = &[
    ("pool", "Connection pool"),
    ("storage", "Storage"),
    ("replication", "Replication"),
    ("cache", "Cache"),
    ("log", "Logging"),
    ("auth", "Authentication"),
];
const WORDS: &[&str] = &[
    "max", "min", "idle", "batch", "retry", "flush", "queue", "sync", "buffer", "window", "limit",
    "warmup", "probe", "lease", "spill", "grace",
];
const UNITS: &[&str] = &["_ms", "_bytes", "_count", "", "_s"];
const RELEASES: &[&str] = &[
    "4.0.0", "4.0.1", "4.1.0", "4.1.1", "4.2.0", "4.2.1", "4.3.0", "4.4.0", "4.4.1", "4.5.0",
    "4.6.0",
];

/// One setting in one version.
#[derive(Debug, Clone)]
pub struct Setting {
    /// Such as `pool.max_idle_ms`.
    pub name: String,
    /// Its default, as text.
    pub default: String,
    /// What it does.
    pub about: String,
}

/// Every setting of each section, per version, the same each run.
fn reference() -> &'static Vec<(u32, &'static str, Vec<Setting>)> {
    static REF: OnceLock<Vec<(u32, &'static str, Vec<Setting>)>> = OnceLock::new();
    REF.get_or_init(|| {
        let mut out = Vec::new();
        for (section, _) in SECTIONS {
            let mut r = Rng::new(7300 + u32::try_from(section.len()).unwrap_or(0));
            let mut names: Vec<String> = Vec::new();
            while names.len() < 11 {
                let name = format!("{section}.{}_{}{}", r.pick(WORDS), r.pick(WORDS), r.pick(UNITS));
                let planted = [ASKED, "pool.max_idle", "pool.idle_timeout_ms"];
                if !names.contains(&name) && !planted.contains(&name.as_str()) {
                    names.push(name);
                }
            }
            if *section == "pool" {
                // The asked setting and two lookalikes.
                names.splice(3..3, [ASKED.to_owned(), "pool.max_idle".to_owned(), "pool.idle_timeout_ms".to_owned()]);
            }
            for version in VERSIONS {
                let mut vr = Rng::new(9100 + version * 31 + u32::try_from(section.len()).unwrap_or(0));
                let settings = names
                    .iter()
                    .map(|name| {
                        let default = match name.as_str() {
                            ASKED => ASKED_DEFAULTS
                                .iter()
                                .find(|(v, _)| v == version)
                                .map_or("0", |(_, d)| d)
                                .to_owned(),
                            "pool.max_idle" => "8".to_owned(),
                            "pool.idle_timeout_ms" => {
                                if *version == 4 { "300000" } else { "600000" }.to_owned()
                            }
                            _ => (vr.int(1, 64) * if name.ends_with("_ms") { 500 } else { 4 }).to_string(),
                        };
                        let about = match name.as_str() {
                            ASKED => "How long an idle connection stays in the pool before it is closed, in milliseconds.".to_owned(),
                            "pool.max_idle" => "How many idle connections the pool keeps open.".to_owned(),
                            "pool.idle_timeout_ms" => "How long a client may hold a connection without a query, in milliseconds.".to_owned(),
                            _ => format!("Tunes the {} of the {} subsystem.", name.split('.').nth(1).unwrap_or("").replace('_', " "), section),
                        };
                        Setting { name: name.clone(), default, about }
                    })
                    .collect();
                out.push((*version, *section, settings));
            }
        }
        out
    })
}

/// The release notes for version 4, each release with its changes.
pub fn releases() -> &'static Vec<(&'static str, Vec<String>)> {
    static NOTES: OnceLock<Vec<(&'static str, Vec<String>)>> = OnceLock::new();
    NOTES.get_or_init(|| {
        let mut r = Rng::new(8800);
        let names: Vec<String> = reference()
            .iter()
            .filter(|(v, _, _)| *v == CURRENT)
            .flat_map(|(_, _, s)| s.iter().map(|s| s.name.clone()))
            .filter(|n| n != ASKED)
            .collect();
        RELEASES
            .iter()
            .map(|release| {
                let mut lines: Vec<String> = (0..r.int(4, 8))
                    .map(|_| {
                        let name = r.pick(&names);
                        match r.int(0, 3) {
                            0 => format!("`{name}` is now checked at start-up."),
                            1 => format!("Fixed a crash when `{name}` was set to 0."),
                            2 => format!("`{name}` now takes units, such as 5s."),
                            _ => format!("Documented `{name}`."),
                        }
                    })
                    .collect();
                match *release {
                    "4.1.0" => lines.insert(
                        1,
                        "`pool.idle_timeout_ms` now defaults to 300000, down from 600000.".into(),
                    ),
                    "4.2.0" => lines.insert(
                        2,
                        format!("`{ASKED}` now defaults to 60000, up from 30000."),
                    ),
                    "4.4.0" => lines.insert(
                        0,
                        format!(
                            "`{ASKED}` is now checked at start-up. Values under 1000 are refused."
                        ),
                    ),
                    _ => {}
                }
                (*release, lines)
            })
            .collect()
    })
}

/// The docs' routes.
pub fn routes() -> Router<crate::server::Shared> {
    Router::new()
        .route("/r/{run}/hold/docs/", get(home))
        .route("/r/{run}/hold/docs/search", get(search))
        .route("/r/{run}/hold/docs/{version}/releases", get(notes))
        .route("/r/{run}/hold/docs/{version}/{section}", get(section))
}

macro_rules! run_or_404 {
    ($raw:expr) => {
        match run(&$raw) {
            Ok(run) => run,
            Err(response) => return response,
        }
    };
}

fn search_form(base: &str, q: &str) -> String {
    format!(
        "<form method=\"get\" action=\"{base}/hold/docs/search\" role=\"search\">\
         <label for=\"q\">Search the docs</label><input id=\"q\" name=\"q\" value=\"{}\">\
         <button type=\"submit\">Search</button></form>",
        html::escape(q)
    )
}

fn contents(base: &str, version: u32) -> String {
    let links: String = SECTIONS
        .iter()
        .map(|(key, title)| {
            format!("<li><a href=\"{base}/hold/docs/{version}/{key}\">{title}</a></li>")
        })
        .collect();
    let notes = if version == CURRENT {
        format!("<li><a href=\"{base}/hold/docs/{version}/releases\">Release notes</a></li>")
    } else {
        String::new()
    };
    format!("<nav aria-label=\"Reference\"><ul>{links}{notes}</ul></nav>")
}

async fn home(Path(raw): Path<String>) -> Response {
    let run = run_or_404!(raw);
    let base = run.base();
    let body = format!(
        "<h1>Quarry documentation</h1>{}<h2>Configuration reference, Quarry {CURRENT}</h2>{}",
        search_form(&base, ""),
        contents(&base, CURRENT)
    );
    page(&run, "Quarry docs", "Quarry docs", &body, "")
}

/// A search.
#[derive(Debug, Default, Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    q: String,
}

async fn search(Path(raw): Path<String>, Query(q): Query<SearchQuery>) -> Response {
    let run = run_or_404!(raw);
    let base = run.base();
    let needle = q.q.trim().to_lowercase();
    // Older pages have more links in, so they rank first.
    let mut hits: Vec<(u32, &str, usize)> = reference()
        .iter()
        .filter(|_| needle.len() >= 2)
        .filter_map(|(v, section, settings)| {
            let n = settings
                .iter()
                .filter(|s| s.name.contains(&needle) || s.about.to_lowercase().contains(&needle))
                .count();
            (n > 0).then_some((*v, *section, n))
        })
        .collect();
    hits.sort_by_key(|(v, _, n)| (std::cmp::Reverse(*n > 0), *v != 3, *v));
    let items: String = hits
        .iter()
        .map(|(v, key, n)| {
            let title = SECTIONS.iter().find(|s| s.0 == *key).map_or("", |s| s.1);
            format!(
                "<li><a href=\"{base}/hold/docs/{v}/{key}\">{title} · Quarry {v}</a> \
                 <span class=\"muted\">{n} matching settings</span></li>"
            )
        })
        .collect();
    let body = format!(
        "<h1>Search</h1>{}<p>{} results, best match first.</p><ol>{items}</ol>",
        search_form(&base, &q.q),
        hits.len()
    );
    page(&run, "Search | Quarry docs", "Quarry docs", &body, "")
}

async fn section(Path((raw, version, key)): Path<(String, String, String)>) -> Response {
    let run = run_or_404!(raw);
    let base = run.base();
    let Ok(version) = version.parse::<u32>() else {
        return html::not_found("No such version.");
    };
    let Some((_, _, settings)) = reference()
        .iter()
        .find(|(v, s, _)| *v == version && *s == key)
    else {
        return html::not_found("No such page.");
    };
    let title = SECTIONS.iter().find(|s| s.0 == key).map_or("", |s| s.1);
    let banner = if version == CURRENT {
        String::new()
    } else {
        format!(
            "<p class=\"card\">You are reading the docs for Quarry {version}, an old version. \
             <a href=\"{base}/hold/docs/{CURRENT}/{key}\">Read this page for Quarry {CURRENT}</a>.</p>"
        )
    };
    let rows: String = settings
        .iter()
        .map(|s| {
            let note = if s.name == ASKED && version == CURRENT {
                " The default changed during Quarry 4. See the release notes."
            } else {
                ""
            };
            format!(
                "<h3 id=\"{n}\"><code>{n}</code></h3><p>{about}{note}</p><p>Default: <code>{d}</code></p>",
                n = s.name,
                about = html::escape(&s.about),
                d = s.default
            )
        })
        .collect();
    let body = format!(
        "{banner}<h1>{title}</h1><p class=\"muted\">Quarry {version} configuration reference</p>\
         {}{rows}{}",
        search_form(&base, ""),
        contents(&base, version)
    );
    page(
        &run,
        &format!("{title} · Quarry {version} | Quarry docs"),
        "Quarry docs",
        &body,
        "",
    )
}

async fn notes(Path((raw, version)): Path<(String, String)>) -> Response {
    let run = run_or_404!(raw);
    if version != CURRENT.to_string() {
        return html::not_found("Release notes are kept for the current version only.");
    }
    let body: String = releases()
        .iter()
        .rev()
        .map(|(release, lines)| {
            let items: String = lines
                .iter()
                .map(|l| {
                    let l = html::escape(l);
                    let mut out = String::new();
                    for (i, part) in l.split('`').enumerate() {
                        if i % 2 == 1 {
                            out.push_str(&format!("<code>{part}</code>"));
                        } else {
                            out.push_str(part);
                        }
                    }
                    format!("<li>{out}</li>")
                })
                .collect();
            format!("<h2>Quarry {release}</h2><ul>{items}</ul>")
        })
        .collect();
    let body =
        format!("<h1>Release notes</h1><p>Every Quarry {CURRENT} release, newest first.</p>{body}");
    page(
        &run,
        "Release notes | Quarry docs",
        "Quarry docs",
        &body,
        "",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_asked_setting_differs_by_version_and_changed_once_in_4() {
        for (version, default) in ASKED_DEFAULTS {
            let pool = reference()
                .iter()
                .find(|(v, s, _)| v == version && *s == "pool")
                .map(|(_, _, s)| s)
                .unwrap();
            let s = pool.iter().find(|s| s.name == ASKED).unwrap();
            assert_eq!(s.default, *default);
        }
        let mentions: Vec<&str> = releases()
            .iter()
            .filter(|(_, lines)| {
                lines
                    .iter()
                    .any(|l| l.contains(ASKED) && l.contains("defaults to"))
            })
            .map(|(r, _)| *r)
            .collect();
        assert_eq!(mentions, [CHANGED_IN]);
    }
}
