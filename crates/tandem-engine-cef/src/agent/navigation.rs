//! Reading DevTools navigation results: did it start, when did it load, where is it.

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
    /// Nothing to wait for: a same-document move, or a download took over.
    Done,
    /// It failed at once, with Chromium's error, such as `net::ERR_CONNECTION_REFUSED`.
    Failed(String),
}

/// Reads a `Page.navigate` result.
pub(crate) fn started(reply: &Value) -> Started {
    let text = |key: &str| reply.get(key).and_then(Value::as_str).unwrap_or_default();
    match text("errorText") {
        "" => {}
        // A download, or a response with no body, took the navigation over.
        "net::ERR_ABORTED" => return Started::Done,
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
            Started::Done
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
}
