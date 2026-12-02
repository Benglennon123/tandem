//! The hook that filters a page's requests and hides parts of it: ad blocking.
//!
//! The app sets one [`RequestFilter`] at start with [`set_request_filter`]. The engine
//! asks it about each subresource request of every tab, the human's and the agents',
//! and about each document that starts loading in a frame. The engine knows nothing of
//! lists or settings, as it knows nothing of the broker. See ADR 0045.
//!
//! The rules here are plain, so they test without CEF.

// Only the `cef` build has tabs to filter. The rules still build and test without it.
#![cfg_attr(not(feature = "cef"), allow(dead_code))]

use std::sync::OnceLock;

use tandem_core::ResourceKind;

/// A request a page is about to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilteredRequest<'a> {
    /// What it asks for.
    pub url: &'a str,
    /// What kind of thing it loads.
    pub kind: ResourceKind,
    /// The HTTP method, such as `GET`.
    pub method: &'a str,
    /// The URL of the tab's top page, which decides the site's override.
    pub page_url: &'a str,
    /// The tab is in a private window.
    pub private: bool,
}

/// Decides which requests a page may make and what it hides. Called from CEF's IO
/// thread for requests and its UI thread for hiding, so it must be quick.
pub trait RequestFilter: Send + Sync {
    /// True to cancel the request.
    fn blocks(&self, request: &FilteredRequest<'_>) -> bool;

    /// A stylesheet to add to a document starting at `frame_url`, in a tab whose top
    /// page is `page_url`, or `None` to add nothing.
    fn hiding_css(&self, frame_url: &str, page_url: &str, private: bool) -> Option<String>;
}

static FILTER: OnceLock<Box<dyn RequestFilter>> = OnceLock::new();

/// Sets the filter, once, before the first tab. Later calls are ignored.
pub fn set_request_filter(filter: impl RequestFilter + 'static) {
    if FILTER.set(Box::new(filter)).is_err() {
        #[cfg(feature = "cef")]
        tracing::warn!("request filter already set");
    }
}

/// The filter, if the app set one.
pub(crate) fn filter() -> Option<&'static dyn RequestFilter> {
    FILTER.get().map(Box::as_ref)
}

/// The kind of a request from CEF's `cef_resource_type_t`.
pub(crate) fn kind_from_cef(resource_type: i32) -> ResourceKind {
    match resource_type {
        0 | 19 => ResourceKind::Document,
        1 | 20 => ResourceKind::Subdocument,
        2 => ResourceKind::Stylesheet,
        3 | 9 | 10 | 15 => ResourceKind::Script,
        4 | 12 => ResourceKind::Image,
        5 => ResourceKind::Font,
        7 | 17 => ResourceKind::Object,
        8 => ResourceKind::Media,
        13 => ResourceKind::Xhr,
        14 => ResourceKind::Ping,
        16 => ResourceKind::CspReport,
        _ => ResourceKind::Other,
    }
}

/// True for URLs worth asking the filter about: web requests only.
pub(crate) fn is_web(url: &str) -> bool {
    let scheme = url.split_once(':').map_or("", |(s, _)| s);
    ["http", "https", "ws", "wss"]
        .iter()
        .any(|s| scheme.eq_ignore_ascii_case(s))
}

/// Script that adds `css` to the document as an adopted stylesheet. It adds no
/// element, so the page's DOM, and an agent's snapshot of it, stay as they were.
pub(crate) fn hiding_script(css: &str) -> String {
    let css = serde_json::to_string(css).unwrap_or_else(|_| "\"\"".to_owned());
    format!(
        "(()=>{{try{{const s=new CSSStyleSheet();s.replaceSync({css});\
         document.adoptedStyleSheets=[...document.adoptedStyleSheets,s];}}catch(e){{}}}})();"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_and_pages_map_to_their_kinds() {
        assert_eq!(kind_from_cef(0), ResourceKind::Document);
        assert_eq!(kind_from_cef(1), ResourceKind::Subdocument);
        assert_eq!(kind_from_cef(20), ResourceKind::Subdocument);
        assert_eq!(kind_from_cef(3), ResourceKind::Script);
        assert_eq!(kind_from_cef(15), ResourceKind::Script);
        assert_eq!(kind_from_cef(13), ResourceKind::Xhr);
        assert_eq!(kind_from_cef(12), ResourceKind::Image);
        assert_eq!(kind_from_cef(6), ResourceKind::Other);
        assert_eq!(kind_from_cef(99), ResourceKind::Other);
    }

    #[test]
    fn only_web_urls_are_filtered() {
        assert!(is_web("https://ads.example/x.js"));
        assert!(is_web("HTTP://ads.example/"));
        assert!(is_web("wss://live.example/socket"));
        assert!(!is_web("data:image/png;base64,AAAA"));
        assert!(!is_web("blob:https://a.example/123"));
        assert!(!is_web("chrome-extension://abc/x.js"));
        assert!(!is_web("no scheme"));
    }

    #[test]
    fn the_stylesheet_is_quoted_into_the_script() {
        let script = hiding_script(".ad{display:none!important}\n\"</script>");
        assert!(script.contains(r#"replaceSync(".ad{display:none!important}\n\"</script>")"#));
        assert!(script.contains("adoptedStyleSheets"));
    }
}
