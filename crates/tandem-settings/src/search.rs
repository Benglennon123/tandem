//! Search engines and the URLs they build.

use serde::{Deserialize, Serialize};
use url::{Url, form_urlencoded};

use crate::SettingsError;

/// Marks where the query goes in a search URL template.
const PLACEHOLDER: &str = "%s";

/// Where the command bar sends text that is not a URL.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SearchEngine {
    /// google.com.
    #[default]
    Google,
    /// duckduckgo.com.
    DuckDuckGo,
    /// kagi.com.
    Kagi,
    /// bing.com.
    Bing,
    /// A URL template with `%s` where the query goes.
    Custom {
        /// For example `https://example.com/search?q=%s`.
        template: String,
    },
}

impl SearchEngine {
    /// The built-in engines, in the order the settings window lists them.
    pub const BUILT_IN: [Self; 4] = [Self::Google, Self::DuckDuckGo, Self::Kagi, Self::Bing];

    /// The name shown to the human.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Kagi => "Kagi",
            Self::Bing => "Bing",
            Self::Custom { .. } => "Custom",
        }
    }

    /// The URL template, with `%s` where the query goes.
    #[must_use]
    pub fn template(&self) -> &str {
        match self {
            Self::Google => "https://www.google.com/search?q=%s",
            Self::DuckDuckGo => "https://duckduckgo.com/?q=%s",
            Self::Kagi => "https://kagi.com/search?q=%s",
            Self::Bing => "https://www.bing.com/search?q=%s",
            Self::Custom { template } => template,
        }
    }

    /// The URL that returns live search suggestions for `query`, as OpenSearch
    /// suggestion JSON: `[query, [suggestion, ...]]`. `None` when the engine has
    /// no public endpoint for it, as with Kagi or a custom template.
    #[must_use]
    pub fn suggest_url(&self, query: &str) -> Option<String> {
        let template = match self {
            Self::Google => "https://suggestqueries.google.com/complete/search?client=firefox&q=%s",
            Self::DuckDuckGo => "https://duckduckgo.com/ac/?type=list&q=%s",
            Self::Bing => "https://api.bing.com/osjson.aspx?query=%s",
            Self::Kagi | Self::Custom { .. } => return None,
        };
        Some(fill(template, query))
    }

    /// The URL that searches for `query`. A custom template that is not valid falls
    /// back to Google, so typing a search always goes somewhere.
    #[must_use]
    pub fn search_url(&self, query: &str) -> String {
        let template = match self {
            Self::Custom { template } if validate_template(template).is_err() => {
                Self::Google.template()
            }
            other => other.template(),
        };
        fill(template, query)
    }
}

fn fill(template: &str, query: &str) -> String {
    let encoded: String = form_urlencoded::byte_serialize(query.as_bytes()).collect();
    template.replace(PLACEHOLDER, &encoded)
}

/// Checks a custom search URL template: it needs `%s` and must be an http or https URL.
///
/// # Errors
///
/// [`SettingsError::MissingPlaceholder`] or [`SettingsError::BadSearchUrl`].
pub fn validate_template(template: &str) -> Result<(), SettingsError> {
    let template = template.trim();
    if !template.contains(PLACEHOLDER) {
        return Err(SettingsError::MissingPlaceholder);
    }
    match Url::parse(&fill(template, "tandem")) {
        Ok(url) if matches!(url.scheme(), "http" | "https") && url.host().is_some() => Ok(()),
        _ => Err(SettingsError::BadSearchUrl),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_engines_encode_the_query() {
        assert_eq!(
            SearchEngine::Google.search_url("rust objc2 appkit"),
            "https://www.google.com/search?q=rust+objc2+appkit"
        );
        assert_eq!(
            SearchEngine::DuckDuckGo.search_url("a&b"),
            "https://duckduckgo.com/?q=a%26b"
        );
        assert_eq!(
            SearchEngine::Kagi.search_url("é"),
            "https://kagi.com/search?q=%C3%A9"
        );
        assert_eq!(
            SearchEngine::Bing.search_url("x"),
            "https://www.bing.com/search?q=x"
        );
    }

    #[test]
    fn suggest_urls_encode_the_query() {
        assert_eq!(
            SearchEngine::Google.suggest_url("a b").as_deref(),
            Some("https://suggestqueries.google.com/complete/search?client=firefox&q=a+b")
        );
        assert_eq!(
            SearchEngine::DuckDuckGo.suggest_url("a&b").as_deref(),
            Some("https://duckduckgo.com/ac/?type=list&q=a%26b")
        );
        assert!(SearchEngine::Bing.suggest_url("x").is_some());
        assert_eq!(SearchEngine::Kagi.suggest_url("x"), None);
        let custom = SearchEngine::Custom {
            template: "https://x.test/?q=%s".to_owned(),
        };
        assert_eq!(custom.suggest_url("x"), None);
    }

    #[test]
    fn custom_template_fills_every_placeholder() {
        let engine = SearchEngine::Custom {
            template: "https://search.example/find?q=%s&again=%s".to_owned(),
        };
        assert_eq!(
            engine.search_url("hi there"),
            "https://search.example/find?q=hi+there&again=hi+there"
        );
    }

    #[test]
    fn bad_custom_template_falls_back_to_google() {
        let engine = SearchEngine::Custom {
            template: "not a url %s".to_owned(),
        };
        assert_eq!(engine.search_url("x"), "https://www.google.com/search?q=x");
    }

    #[test]
    fn validation() {
        assert!(validate_template("https://example.com/?q=%s").is_ok());
        assert!(validate_template("  http://localhost:8080/s?q=%s ").is_ok());
        assert!(matches!(
            validate_template("https://example.com/"),
            Err(SettingsError::MissingPlaceholder)
        ));
        assert!(matches!(
            validate_template("javascript:alert(%s)"),
            Err(SettingsError::BadSearchUrl)
        ));
        assert!(matches!(
            validate_template("example.com/?q=%s"),
            Err(SettingsError::BadSearchUrl)
        ));
    }

    #[test]
    fn serializes_with_a_kind_tag() {
        let json = serde_json::to_string(&SearchEngine::DuckDuckGo).unwrap_or_default();
        assert_eq!(json, r#"{"kind":"duck_duck_go"}"#);
        let custom: SearchEngine =
            serde_json::from_str(r#"{"kind":"custom","template":"https://x.test/?q=%s"}"#)
                .unwrap_or_default();
        assert_eq!(custom.template(), "https://x.test/?q=%s");
    }
}
