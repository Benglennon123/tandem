//! Reading `navigate`'s arguments: a URL, or one step through the tab's history.

use serde::{Deserialize, Serialize};
use url::Url;

use crate::action::Action;

/// A step through a tab's history, for `navigate(tab, to)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HistoryStep {
    /// The previous page in the tab's history.
    Back,
    /// The next page in the tab's history.
    Forward,
    /// The current page again.
    Reload,
}

impl HistoryStep {
    /// The action this step asks for.
    #[must_use]
    pub fn action(self) -> Action {
        match self {
            Self::Back => Action::Back,
            Self::Forward => Action::Forward,
            Self::Reload => Action::Reload,
        }
    }
}

/// Why `navigate`'s arguments were refused. Each message says what to pass instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavArgError {
    /// Neither `url` nor `to` was given.
    Missing,
    /// Both `url` and `to` were given.
    Both,
    /// `url` does not parse as a URL.
    BadUrl(String),
    /// `url` uses a scheme agents may not load, such as `javascript:`.
    Scheme(String),
}

impl std::fmt::Display for NavArgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => f.write_str("pass url, or to: back, forward or reload"),
            Self::Both => f.write_str("pass url or to, not both"),
            Self::BadUrl(why) => write!(
                f,
                "bad url ({why}). Pass an absolute URL such as https://example.com"
            ),
            Self::Scheme(scheme) => write!(
                f,
                "{scheme}: URLs are not allowed. Pass an http or https URL"
            ),
        }
    }
}

impl std::error::Error for NavArgError {}

/// Schemes an agent may load. Everything else, `javascript:` above all, is refused:
/// there is no tool that runs page JavaScript.
const ALLOWED_SCHEMES: [&str; 5] = ["http", "https", "file", "about", "data"];

/// The action `navigate(tab, url | to)` asks for. Exactly one of `url` and `to` must
/// be given.
///
/// A `url` with no scheme, such as `example.com/a`, gets `https://`.
///
/// # Errors
///
/// [`NavArgError`] when both or neither are given, or the URL is bad or not allowed.
pub fn action(url: Option<&str>, to: Option<HistoryStep>) -> Result<Action, NavArgError> {
    let url = url.map(str::trim).filter(|u| !u.is_empty());
    match (url, to) {
        (None, None) => Err(NavArgError::Missing),
        (Some(_), Some(_)) => Err(NavArgError::Both),
        (None, Some(step)) => Ok(step.action()),
        (Some(raw), None) => parse_url(raw).map(|url| Action::Navigate { url }),
    }
}

fn parse_url(raw: &str) -> Result<Url, NavArgError> {
    let url = match Url::parse(raw) {
        Ok(url) => url,
        Err(url::ParseError::RelativeUrlWithoutBase) => {
            Url::parse(&format!("https://{raw}")).map_err(|e| NavArgError::BadUrl(e.to_string()))?
        }
        Err(e) => return Err(NavArgError::BadUrl(e.to_string())),
    };
    if ALLOWED_SCHEMES.contains(&url.scheme()) && !is_browser_page(url.as_str()) {
        Ok(url)
    } else {
        Err(NavArgError::Scheme(url.scheme().to_owned()))
    }
}

/// Schemes of the browser's own pages, such as `chrome://webrtc-internals`.
const BROWSER_SCHEMES: [&str; 5] = [
    "chrome",
    "chrome-untrusted",
    "chrome-extension",
    "chrome-search",
    "devtools",
];

/// `about:` pages that are plain pages. Chromium may load any other `about:` page as
/// the `chrome://` page of the same name.
const PLAIN_ABOUT: [&str; 2] = ["about:blank", "about:srcdoc"];

/// True for the browser's own pages: `chrome://` and the like, an `about:` page other
/// than `about:blank`, and the source of one. They can show other tabs' data, such as
/// `chrome://webrtc-internals` does, so only the human sees them. Agents never load,
/// take or read one. Text that is not a URL is not a browser page.
#[must_use]
pub fn is_browser_page(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url.trim()) else {
        return false;
    };
    match parsed.scheme() {
        "view-source" => is_browser_page(parsed.path()),
        "about" => {
            let page = format!("about:{}", parsed.path());
            !PLAIN_ABOUT.contains(&page.as_str())
        }
        scheme => BROWSER_SCHEMES.contains(&scheme),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nav(url: &str) -> Action {
        Action::Navigate {
            url: Url::parse(url).unwrap(),
        }
    }

    #[test]
    fn a_url_loads_that_url() {
        let got = action(Some("http://127.0.0.1:8080/a?b=1"), None);
        assert_eq!(got, Ok(nav("http://127.0.0.1:8080/a?b=1")));
    }

    #[test]
    fn a_bare_host_gets_https() {
        let got = action(Some(" example.com/docs "), None);
        assert_eq!(got, Ok(nav("https://example.com/docs")));
    }

    #[test]
    fn to_steps_through_history() {
        assert_eq!(action(None, Some(HistoryStep::Back)), Ok(Action::Back));
        assert_eq!(
            action(None, Some(HistoryStep::Forward)),
            Ok(Action::Forward)
        );
        assert_eq!(action(None, Some(HistoryStep::Reload)), Ok(Action::Reload));
    }

    #[test]
    fn exactly_one_of_url_and_to() {
        assert_eq!(action(None, None), Err(NavArgError::Missing));
        assert_eq!(action(Some("  "), None), Err(NavArgError::Missing));
        assert_eq!(
            action(Some("https://a.test"), Some(HistoryStep::Back)),
            Err(NavArgError::Both)
        );
    }

    #[test]
    fn page_javascript_is_refused() {
        let err = action(Some("javascript:alert(1)"), None).unwrap_err();
        assert_eq!(err, NavArgError::Scheme("javascript".into()));
        assert!(err.to_string().contains("http or https"));
    }

    #[test]
    fn browser_pages_are_refused() {
        for url in [
            "chrome://webrtc-internals",
            "CHROME://gpu",
            "chrome://settings/passwords",
            "devtools://devtools/bundled/inspector.html",
            "chrome-extension://abc/options.html",
            "about:gpu",
            "about:version",
        ] {
            let err = action(Some(url), None).unwrap_err();
            assert!(matches!(err, NavArgError::Scheme(_)), "{url}");
        }
        assert_eq!(action(Some("about:blank"), None), Ok(nav("about:blank")));
    }

    #[test]
    fn browser_pages_are_told_apart() {
        for url in [
            "chrome://webrtc-internals/",
            "chrome-untrusted://print/",
            "about:credits",
            "view-source:chrome://version",
        ] {
            assert!(is_browser_page(url), "{url}");
        }
        for url in [
            "https://meet.google.com/abc",
            "about:blank",
            "about:srcdoc",
            "data:text/html,hi",
            "file:///tmp/a.html",
            "view-source:https://example.com/",
            "chrome",
            "",
        ] {
            assert!(!is_browser_page(url), "{url}");
        }
    }

    #[test]
    fn a_broken_url_says_what_to_pass() {
        let err = action(Some("http://[::1"), None).unwrap_err();
        assert!(matches!(err, NavArgError::BadUrl(_)));
        assert!(err.to_string().contains("https://example.com"));
    }

    #[test]
    fn steps_read_as_agents_write_them() {
        let step: HistoryStep = serde_json::from_str("\"forward\"").unwrap();
        assert_eq!(step, HistoryStep::Forward);
        assert!(serde_json::from_str::<HistoryStep>("\"up\"").is_err());
    }
}
