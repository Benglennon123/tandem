//! Matching a `url` check against the tab's final URL.
//!
//! The run's base, such as `/r/abc`, is stripped first, so task files name fixture paths
//! like `/shop/item/104` and never a run.

use std::collections::BTreeMap;

use super::matcher::as_text;
use serde_json::Value;

/// What a `url` check asks of the final URL.
#[derive(Debug, Clone, Copy)]
pub struct UrlRule<'a> {
    /// The path must equal this.
    pub path: Option<&'a str>,
    /// The path must start with this.
    pub path_prefix: Option<&'a str>,
    /// These query parameters must be present with these values.
    pub query: &'a BTreeMap<String, String>,
}

/// Every way `final_url` fails the rule. Empty when it passes.
pub fn failures(final_url: Option<&str>, base: &str, rule: &UrlRule<'_>) -> Vec<String> {
    let Some(raw) = final_url else {
        return vec!["no final URL was given".to_owned()];
    };
    let Ok(parsed) = url::Url::parse(raw)
        .or_else(|_| url::Url::parse("http://127.0.0.1/").and_then(|origin| origin.join(raw)))
    else {
        return vec![format!("{raw:?} is not a URL")];
    };
    let path = relative_path(parsed.path(), base);
    let mut out = Vec::new();
    if let Some(want) = rule.path
        && normalize_path(&path) != normalize_path(want)
    {
        out.push(format!("path is {path:?}, expected {want:?}"));
    }
    if let Some(prefix) = rule.path_prefix
        && !path.starts_with(prefix)
    {
        out.push(format!("path {path:?} does not start with {prefix:?}"));
    }
    let pairs: Vec<(String, String)> = parsed.query_pairs().into_owned().collect();
    for (key, want) in rule.query {
        let want_text = as_text(&Value::String(want.clone()));
        let found = pairs
            .iter()
            .any(|(k, v)| k == key && as_text(&Value::String(v.clone())) == want_text);
        if !found {
            out.push(format!("query has no {key}={want:?}"));
        }
    }
    out
}

/// The path below the run's base. Paths outside it are returned whole.
pub fn relative_path(path: &str, base: &str) -> String {
    match path.strip_prefix(base) {
        Some("") => "/".to_owned(),
        Some(rest) if rest.starts_with('/') => rest.to_owned(),
        _ => path.to_owned(),
    }
}

fn normalize_path(path: &str) -> &str {
    let path = path.strip_suffix("index.html").unwrap_or(path);
    match path.strip_suffix('/') {
        Some("") | None => {
            if path.is_empty() {
                "/"
            } else {
                path
            }
        }
        Some(trimmed) => trimmed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(
        url: &str,
        path: Option<&str>,
        prefix: Option<&str>,
        query: &[(&str, &str)],
    ) -> Vec<String> {
        let query: BTreeMap<String, String> = query
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        failures(
            Some(url),
            "/r/t1",
            &UrlRule {
                path,
                path_prefix: prefix,
                query: &query,
            },
        )
    }

    #[test]
    fn strips_the_run_base() {
        assert!(
            check(
                "http://127.0.0.1:8740/r/t1/nav/guides/",
                Some("/nav/guides"),
                None,
                &[]
            )
            .is_empty()
        );
        assert!(
            check(
                "/r/t1/nav/guides/index.html",
                Some("/nav/guides/"),
                None,
                &[]
            )
            .is_empty()
        );
        assert!(check("http://127.0.0.1:8740/r/t1", Some("/"), None, &[]).is_empty());
        assert!(!check("http://127.0.0.1:8740/r/t2/nav/", Some("/nav/"), None, &[]).is_empty());
    }

    #[test]
    fn matches_prefix_and_query() {
        let url = "http://127.0.0.1:8740/r/t1/spa/app/projects/orion/members?tab=All#x";
        assert!(
            check(
                url,
                None,
                Some("/spa/app/projects/orion"),
                &[("tab", "all")]
            )
            .is_empty()
        );
        assert_eq!(check(url, None, Some("/shop"), &[("tab", "none")]).len(), 2);
    }

    #[test]
    fn a_missing_url_fails() {
        let rule = UrlRule {
            path: Some("/"),
            path_prefix: None,
            query: &BTreeMap::new(),
        };
        assert_eq!(failures(None, "/r/t1", &rule).len(), 1);
    }
}
