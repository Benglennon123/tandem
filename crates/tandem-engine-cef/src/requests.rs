//! Plain logic behind the request handler: login prompts, certificate exceptions and
//! links that belong to another app. No CEF types, so it is tested in every build.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use url::Url;

use crate::site::{Copy, Field};

/// Schemes Chromium loads itself. Anything else belongs to another app.
const WEB_SCHEMES: &[&str] = &[
    "http",
    "https",
    "file",
    "about",
    "data",
    "blob",
    "javascript",
    "filesystem",
    "ws",
    "wss",
    "chrome",
    "chrome-error",
    "chrome-extension",
    "devtools",
    "view-source",
];

/// Schemes safe to hand to their app straight away when you clicked the link.
/// Each only opens a draft or a dialer. Nothing is sent without you.
const QUIET_SCHEMES: &[&str] = &["mailto", "tel", "sms", "facetime", "facetime-audio"];

/// The scheme of a URL another app should open, such as `mailto` or `zoommtg`.
/// `None` for web URLs and for text that is not a URL.
#[must_use]
pub(crate) fn external_scheme(url: &str) -> Option<String> {
    let scheme = Url::parse(url).ok()?.scheme().to_ascii_lowercase();
    (!WEB_SCHEMES.contains(&scheme.as_str())).then_some(scheme)
}

/// tandem's own scheme. A page going to a `tandem://` URL goes to the app, never to
/// another app, as the account sign-in redirect does. See ADR 0063.
pub(crate) const APP_SCHEME: &str = "tandem";

/// True when a link to another app may open without asking: a quiet scheme, from
/// a click. Pages that open apps on their own always ask.
#[must_use]
pub(crate) fn opens_without_asking(scheme: &str, user_gesture: bool) -> bool {
    user_gesture && QUIET_SCHEMES.contains(&scheme)
}

/// The prompt before a page opens another app.
#[must_use]
pub(crate) fn open_app_copy(host: &str, scheme: &str) -> Copy {
    Copy {
        title: format!("{host} wants to open another app"),
        message: format!("It asked to open a {scheme} link."),
        fields: Vec::new(),
        accept: "Open".to_owned(),
        decline: Some("Cancel".to_owned()),
        reason: format!("{host} wants to open another app"),
    }
}

/// The prompt for an HTTP login. `realm` is the site's own name for the area.
#[must_use]
pub(crate) fn login_copy(host: &str, realm: &str, is_proxy: bool) -> Copy {
    let title = if is_proxy {
        format!("The proxy {host} needs you to sign in")
    } else {
        format!("{host} needs you to sign in")
    };
    let message = if realm.trim().is_empty() {
        String::new()
    } else {
        format!("It says: {}", realm.trim())
    };
    Copy {
        reason: title.clone(),
        title,
        message,
        fields: vec![
            Field {
                placeholder: "Username".to_owned(),
                ..Field::default()
            },
            Field {
                placeholder: "Password".to_owned(),
                secret: true,
                ..Field::default()
            },
        ],
        accept: "Sign in".to_owned(),
        decline: Some("Cancel".to_owned()),
    }
}

/// Hosts whose broken certificate you chose to accept. Kept until the app quits,
/// never written to disk, as other browsers do.
#[derive(Debug, Default)]
pub(crate) struct TrustedHosts {
    hosts: Mutex<HashSet<String>>,
}

impl TrustedHosts {
    /// Trusts the host of `url`, with its port. Returns false if it has none.
    pub(crate) fn trust(&self, url: &str) -> bool {
        let Some(key) = host_key(url) else {
            return false;
        };
        self.lock().insert(key);
        true
    }

    /// True when you accepted the certificate for this URL's host and port.
    #[must_use]
    pub(crate) fn is_trusted(&self, url: &str) -> bool {
        host_key(url).is_some_and(|key| self.lock().contains(&key))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.hosts.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `host:port`, so trusting a dev server on one port leaves the others alone.
fn host_key(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    let host = url.host_str().filter(|h| !h.is_empty())?;
    Some(format!(
        "{}:{}",
        host.to_ascii_lowercase(),
        url.port_or_known_default()?
    ))
}

/// The hosts trusted in this run of the app.
pub(crate) static TRUSTED: std::sync::LazyLock<TrustedHosts> =
    std::sync::LazyLock::new(TrustedHosts::default);

/// True for the URL Chromium gives its own error page, which it commits after a
/// failed load.
#[must_use]
pub(crate) fn is_error_page(url: &str) -> bool {
    url.starts_with("chrome-error:")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chromium_error_page_is_recognized() {
        assert!(is_error_page("chrome-error://chromewebdata/"));
        assert!(!is_error_page("https://example.com/"));
        assert!(!is_error_page("about:blank"));
    }

    #[test]
    fn web_urls_stay_in_the_browser() {
        for url in [
            "https://example.com",
            "http://a.test/x",
            "about:blank",
            "data:text/plain,hi",
            "file:///tmp/a.html",
            "javascript:void(0)",
        ] {
            assert_eq!(external_scheme(url), None, "{url}");
        }
    }

    #[test]
    fn tandem_links_are_tandem_scheme() {
        assert_eq!(
            external_scheme("tandem://auth/callback?code=a&state=b").as_deref(),
            Some(APP_SCHEME)
        );
        assert_eq!(
            external_scheme("TANDEM://auth").as_deref(),
            Some(APP_SCHEME)
        );
    }

    #[test]
    fn app_links_name_their_scheme() {
        assert_eq!(
            external_scheme("mailto:ada@example.com").as_deref(),
            Some("mailto")
        );
        assert_eq!(
            external_scheme("zoommtg://zoom.us/join?x=1").as_deref(),
            Some("zoommtg")
        );
        assert_eq!(external_scheme("SLACK://open").as_deref(), Some("slack"));
        assert_eq!(external_scheme("not a url"), None);
    }

    #[test]
    fn only_clicked_quiet_links_skip_the_prompt() {
        assert!(opens_without_asking("mailto", true));
        assert!(!opens_without_asking("mailto", false));
        assert!(!opens_without_asking("zoommtg", true));
    }

    #[test]
    fn login_asks_for_a_name_and_a_hidden_password() {
        let copy = login_copy("router.local", " Admin area ", false);
        assert_eq!(copy.title, "router.local needs you to sign in");
        assert_eq!(copy.message, "It says: Admin area");
        assert_eq!(copy.fields.len(), 2);
        assert!(!copy.fields[0].secret);
        assert!(copy.fields[1].secret);
        assert_eq!(copy.accept, "Sign in");
        assert!(login_copy("p", "", true).title.starts_with("The proxy"));
        assert!(login_copy("p", "  ", false).message.is_empty());
    }

    #[test]
    fn trust_is_per_host_and_port() {
        let trusted = TrustedHosts::default();
        assert!(!trusted.is_trusted("https://self-signed.test/"));
        assert!(trusted.trust("https://Self-Signed.test/login"));
        assert!(trusted.is_trusted("https://self-signed.test/other"));
        assert!(trusted.is_trusted("https://self-signed.test:443/"));
        assert!(!trusted.is_trusted("https://self-signed.test:8443/"));
        assert!(!trusted.is_trusted("https://other.test/"));
        assert!(!trusted.trust("about:blank"));
    }
}
