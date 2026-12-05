//! Reading DevTools navigation results: did it start, when did it load, where is it,
//! and which history entry is one step back or forward.

use serde_json::Value;
use url::Url;

/// What `Page.navigate` answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Started {
    /// A new document is loading. Wait for its `load`.
    Document {
        /// The frame it loads in.
        frame: String,
        /// The loader to wait for.
        loader: String,
    },
    /// Nothing to wait for: a same-document move.
    Done,
    /// A download, or a response with no body, took the navigation over.
    Aborted,
    /// It failed at once, with Chromium's error, such as `net::ERR_CONNECTION_REFUSED`.
    Failed(String),
}

/// Reads a `Page.navigate` result.
pub(crate) fn started(reply: &Value) -> Started {
    let text = |key: &str| reply.get(key).and_then(Value::as_str).unwrap_or_default();
    match text("errorText") {
        "" => {}
        // A download, or a response with no body, took the navigation over.
        "net::ERR_ABORTED" => return Started::Aborted,
        error => return Started::Failed(error.to_owned()),
    }
    match (text("frameId"), text("loaderId")) {
        (frame, loader) if !frame.is_empty() && !loader.is_empty() => Started::Document {
            frame: frame.to_owned(),
            loader: loader.to_owned(),
        },
        _ => Started::Done,
    }
}

/// True for the `Page.lifecycleEvent` that says this loader's document loaded.
pub(crate) fn is_load(method: &str, params: &Value, frame: &str, loader: &str) -> bool {
    let text = |key: &str| params.get(key).and_then(Value::as_str);
    method == "Page.lifecycleEvent"
        && text("name") == Some("load")
        && text("frameId") == Some(frame)
        && text("loaderId") == Some(loader)
}

/// The loader of a new document `frame` started loading, from a
/// `Page.frameStartedNavigating`. A page's script can replace the document a navigation
/// asked for before it loads, as YouTube does when it reloads a watch page with
/// `&themeRefresh=1`. The first document then never reports `load`, so the wait
/// follows the new one.
pub(crate) fn replaced_by(method: &str, params: &Value, frame: &str) -> Option<String> {
    let text = |key: &str| params.get(key).and_then(Value::as_str);
    (method == "Page.frameStartedNavigating"
        && text("frameId") == Some(frame)
        && text("navigationType") == Some("differentDocument"))
    .then(|| text("loaderId").map(str::to_owned))
    .flatten()
}

/// The URL and title of the current entry of a `Page.getNavigationHistory` result.
pub(crate) fn current_entry(history: &Value) -> (Option<Url>, String) {
    let entry = history
        .get("currentIndex")
        .and_then(Value::as_u64)
        .and_then(|i| history.get("entries")?.get(usize::try_from(i).ok()?));
    let text = |key: &str| {
        entry
            .and_then(|e| e.get(key))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    (Url::parse(&text("url")).ok(), text("title"))
}

/// The ID of the history entry one step back, or forward, from the current one in
/// a `Page.getNavigationHistory` result. `None` at the end of history.
pub(crate) fn step_entry(history: &Value, forward: bool) -> Option<i64> {
    let current = history.get("currentIndex")?.as_i64()?;
    let index = if forward { current + 1 } else { current - 1 };
    history
        .get("entries")?
        .get(usize::try_from(index).ok()?)?
        .get("id")?
        .as_i64()
}

/// The main frame's ID from a `Page.getFrameTree` result.
pub(crate) fn main_frame(tree: &Value) -> Option<String> {
    let id = tree.get("frameTree")?.get("frame")?.get("id")?.as_str()?;
    Some(id.to_owned())
}

/// The main frame's ID and its document's loader ID, from a `Page.getFrameTree`
/// result. The loader changes with each new document, and not on a move within one.
pub(crate) fn main_document(tree: &Value) -> Option<(String, String)> {
    let frame = tree.get("frameTree")?.get("frame")?;
    let text = |key: &str| frame.get(key)?.as_str().map(str::to_owned);
    Some((text("id")?, text("loaderId")?))
}

/// True for the event that ends a history step or reload of the main frame: a new
/// document's `load`, a move within the document, or a page restored from the
/// back-forward cache.
pub(crate) fn is_settled(method: &str, params: &Value, frame: &str) -> bool {
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    match method {
        "Page.lifecycleEvent" => {
            text(params, "name").as_deref() == Some("load")
                && text(params, "frameId").as_deref() == Some(frame)
        }
        "Page.navigatedWithinDocument" => text(params, "frameId").as_deref() == Some(frame),
        "Page.frameNavigated" => {
            let navigated = params.get("frame").unwrap_or(&Value::Null);
            text(navigated, "id").as_deref() == Some(frame)
                && text(params, "type").as_deref() == Some("BackForwardCacheRestore")
        }
        _ => false,
    }
}

/// True for the event that says the page began a download.
pub(crate) fn is_download_start(method: &str) -> bool {
    matches!(
        method,
        "Page.downloadWillBegin" | "Browser.downloadWillBegin"
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_navigation_starts_a_document_fails_or_needs_no_wait() {
        let reply = json!({ "frameId": "F", "loaderId": "L" });
        assert_eq!(
            started(&reply),
            Started::Document {
                frame: "F".into(),
                loader: "L".into()
            }
        );
        let refused =
            json!({ "frameId": "F", "loaderId": "L", "errorText": "net::ERR_CONNECTION_REFUSED" });
        assert_eq!(
            started(&refused),
            Started::Failed("net::ERR_CONNECTION_REFUSED".into())
        );
        assert_eq!(
            started(&json!({ "frameId": "F", "errorText": "net::ERR_ABORTED" })),
            Started::Aborted
        );
        // A fragment change keeps the document, so there is no loader.
        assert_eq!(started(&json!({ "frameId": "F" })), Started::Done);
    }

    #[test]
    fn only_the_load_of_our_loader_counts() {
        let load = json!({ "frameId": "F", "loaderId": "L", "name": "load" });
        assert!(is_load("Page.lifecycleEvent", &load, "F", "L"));
        assert!(!is_load("Page.lifecycleEvent", &load, "F", "other"));
        let dom = json!({ "frameId": "F", "loaderId": "L", "name": "DOMContentLoaded" });
        assert!(!is_load("Page.lifecycleEvent", &dom, "F", "L"));
        assert!(!is_load("Page.frameNavigated", &load, "F", "L"));
    }

    #[test]
    fn a_document_the_page_starts_in_its_place_is_followed() {
        let started = |frame: &str, kind: &str| json!({ "frameId": frame, "loaderId": "L2", "navigationType": kind, "url": "https://a.example/?x=1" });
        let method = "Page.frameStartedNavigating";
        assert_eq!(
            replaced_by(method, &started("F", "differentDocument"), "F").as_deref(),
            Some("L2")
        );
        assert_eq!(
            replaced_by(method, &started("child", "differentDocument"), "F"),
            None
        );
        assert_eq!(
            replaced_by(method, &started("F", "sameDocument"), "F"),
            None
        );
        assert_eq!(
            replaced_by(
                "Page.frameNavigated",
                &started("F", "differentDocument"),
                "F"
            ),
            None
        );
    }

    #[test]
    fn the_result_reads_the_current_history_entry() {
        let history = json!({
            "currentIndex": 1,
            "entries": [
                { "url": "about:blank", "title": "" },
                { "url": "http://127.0.0.1:8740/read/table.html", "title": "Orders" },
            ],
        });
        let (url, title) = current_entry(&history);
        assert_eq!(
            url.map(String::from).as_deref(),
            Some("http://127.0.0.1:8740/read/table.html")
        );
        assert_eq!(title, "Orders");
        assert_eq!(current_entry(&json!({})), (None, String::new()));
    }

    #[test]
    fn a_step_finds_the_entry_next_to_the_current_one() {
        let history = json!({
            "currentIndex": 1,
            "entries": [{ "id": 10 }, { "id": 11 }, { "id": 12 }],
        });
        assert_eq!(step_entry(&history, false), Some(10));
        assert_eq!(step_entry(&history, true), Some(12));
        let start = json!({ "currentIndex": 0, "entries": [{ "id": 3 }] });
        assert_eq!(step_entry(&start, false), None);
        assert_eq!(step_entry(&start, true), None);
    }

    #[test]
    fn the_main_frame_comes_from_the_tree() {
        let tree = json!({ "frameTree": { "frame": { "id": "M" }, "childFrames": [] } });
        assert_eq!(main_frame(&tree).as_deref(), Some("M"));
        assert_eq!(main_frame(&json!({})), None);
        assert_eq!(main_document(&tree), None, "no loader");
        let tree = json!({ "frameTree": { "frame": { "id": "M", "loaderId": "L1" } } });
        assert_eq!(
            main_document(&tree),
            Some(("M".to_owned(), "L1".to_owned()))
        );
    }

    #[test]
    fn a_step_settles_on_load_same_document_moves_and_cache_restores() {
        let load = json!({ "frameId": "M", "loaderId": "any", "name": "load" });
        assert!(is_settled("Page.lifecycleEvent", &load, "M"));
        assert!(!is_settled("Page.lifecycleEvent", &load, "child"));
        let dom = json!({ "frameId": "M", "name": "DOMContentLoaded" });
        assert!(!is_settled("Page.lifecycleEvent", &dom, "M"));
        let spa = json!({ "frameId": "M", "url": "http://a.test/#b" });
        assert!(is_settled("Page.navigatedWithinDocument", &spa, "M"));
        let restored = json!({ "frame": { "id": "M" }, "type": "BackForwardCacheRestore" });
        assert!(is_settled("Page.frameNavigated", &restored, "M"));
        let fresh = json!({ "frame": { "id": "M" }, "type": "Navigation" });
        assert!(!is_settled("Page.frameNavigated", &fresh, "M"));
    }

    #[test]
    fn a_download_start_is_either_domains_event() {
        assert!(is_download_start("Page.downloadWillBegin"));
        assert!(is_download_start("Browser.downloadWillBegin"));
        assert!(!is_download_start("Page.downloadProgress"));
    }
}
