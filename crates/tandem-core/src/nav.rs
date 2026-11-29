//! Where `navigate` goes: a URL, or one step through the tab's history.

use serde::{Deserialize, Serialize};
use url::Url;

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
    /// The name agents pass in `to`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Back => "back",
            Self::Forward => "forward",
            Self::Reload => "reload",
        }
    }
}

/// A checked `navigate` target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavTarget {
    /// Load this URL.
    Url(Url),
    /// Take one step through history.
    History(HistoryStep),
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

impl NavTarget {
    /// Checks `navigate`'s arguments. Exactly one of `url` and `to` must be given.
    ///
    /// A `url` with no scheme, such as `example.com/a`, gets `https://`.
    ///
    /// # Errors
    ///
    /// [`NavArgError`] when both or neither are given, or the URL is bad or not allowed.
    pub fn from_args(url: Option<&str>, to: Option<HistoryStep>) -> Result<Self, NavArgError> {
        let url = url.map(str::trim).filter(|u| !u.is_empty());
        match (url, to) {
            (None, None) => Err(NavArgError::Missing),
            (Some(_), Some(_)) => Err(NavArgError::Both),
            (None, Some(step)) => Ok(Self::History(step)),
            (Some(raw), None) => parse_url(raw).map(Self::Url),
        }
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
    if ALLOWED_SCHEMES.contains(&url.scheme()) {
        Ok(url)
    } else {
        Err(NavArgError::Scheme(url.scheme().to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_url_loads_that_url() {
        let target = NavTarget::from_args(Some("http://127.0.0.1:8080/a?b=1"), None);
        assert_eq!(
            target,
            Ok(NavTarget::Url(
                Url::parse("http://127.0.0.1:8080/a?b=1").unwrap()
            ))
        );
    }

    #[test]
    fn a_bare_host_gets_https() {
        let target = NavTarget::from_args(Some(" example.com/docs "), None);
        assert_eq!(
            target,
            Ok(NavTarget::Url(
                Url::parse("https://example.com/docs").unwrap()
            ))
        );
    }

    #[test]
    fn to_steps_through_history() {
        for step in [HistoryStep::Back, HistoryStep::Forward, HistoryStep::Reload] {
            assert_eq!(
                NavTarget::from_args(None, Some(step)),
                Ok(NavTarget::History(step))
            );
        }
    }

    #[test]
    fn exactly_one_of_url_and_to() {
        assert_eq!(NavTarget::from_args(None, None), Err(NavArgError::Missing));
        assert_eq!(
            NavTarget::from_args(Some("  "), None),
            Err(NavArgError::Missing)
        );
        assert_eq!(
            NavTarget::from_args(Some("https://a.test"), Some(HistoryStep::Back)),
            Err(NavArgError::Both)
        );
    }

    #[test]
    fn page_javascript_is_refused() {
        let err = NavTarget::from_args(Some("javascript:alert(1)"), None).unwrap_err();
        assert_eq!(err, NavArgError::Scheme("javascript".into()));
        assert!(err.to_string().contains("http or https"));
    }

    #[test]
    fn a_broken_url_says_what_to_pass() {
        let err = NavTarget::from_args(Some("http://[::1"), None).unwrap_err();
        assert!(matches!(err, NavArgError::BadUrl(_)));
        assert!(err.to_string().contains("https://example.com"));
    }

    #[test]
    fn steps_read_as_agents_write_them() {
        let step: HistoryStep = serde_json::from_str("\"forward\"").unwrap();
        assert_eq!(step, HistoryStep::Forward);
        assert_eq!(step.as_str(), "forward");
        assert!(serde_json::from_str::<HistoryStep>("\"up\"").is_err());
    }
}
