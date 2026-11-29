//! What an agent tab does at an HTTP login or a bad certificate: it fails fast with a
//! one-line error, never a prompt the agent cannot see. See ADR 0027.
//!
//! - An HTTP login (basic or digest auth) goes unanswered, so the load fails. The error
//!   says to put the user and password in the URL, which Chromium sends when the site
//!   asks, or to call `tandem.requestHuman`.
//! - A certificate error cancels the load, as Chromium does by default. The error names
//!   the problem and says to call `tandem.requestHuman`. A certificate the human accepted
//!   earlier this session is trusted, as in the human's tabs.

/// Chromium's load error, said so an agent knows how to get through.
pub(crate) fn explain(url: &url::Url, reason: String) -> String {
    let mut host = url.host_str().unwrap_or_default().to_owned();
    if let Some(port) = url.port() {
        host = format!("{host}:{port}");
    }
    if is_login_error(&reason) {
        login_error(&host, reason.contains("PROXY"))
    } else if is_certificate_error(&reason) {
        certificate_error(&host, &reason)
    } else {
        reason
    }
}

/// True for Chromium's error when a site's HTTP login went unanswered.
pub(crate) fn is_login_error(text: &str) -> bool {
    matches!(
        text.trim_start_matches("net::"),
        "ERR_INVALID_AUTH_CREDENTIALS" | "ERR_UNEXPECTED_PROXY_AUTH" | "ERR_PROXY_AUTH_REQUESTED"
    )
}

/// The error for a navigation that hit an HTTP login. `host` carries any port.
pub(crate) fn login_error(host: &str, is_proxy: bool) -> String {
    if is_proxy {
        return format!("the proxy for {host} asks for a sign in. Call tandem.requestHuman");
    }
    format!(
        "{host} asks for an HTTP sign in. Navigate to the URL with the user and password \
         in it, as http://user:password@{host}/path, or call tandem.requestHuman"
    )
}

/// True for Chromium's certificate errors, such as `net::ERR_CERT_DATE_INVALID`.
pub(crate) fn is_certificate_error(text: &str) -> bool {
    text.trim_start_matches("net::").starts_with("ERR_CERT_")
}

/// The error for a load that failed on a certificate. `text` is Chromium's, such as
/// `ERR_CERT_AUTHORITY_INVALID`.
pub(crate) fn certificate_error(host: &str, text: &str) -> String {
    format!(
        "{host} has a certificate Chromium does not trust ({text}). Agents cannot accept \
         it. Call tandem.requestHuman"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_says_how_to_get_through() {
        assert_eq!(
            login_error("127.0.0.1:8740", false),
            "127.0.0.1:8740 asks for an HTTP sign in. Navigate to the URL with the user and \
             password in it, as http://user:password@127.0.0.1:8740/path, or call tandem.requestHuman"
        );
        assert!(login_error("corp.example", true).ends_with("Call tandem.requestHuman"));
    }

    #[test]
    fn load_errors_are_explained() {
        let url = url::Url::parse("http://127.0.0.1:8740/x").unwrap();
        let login = explain(&url, "net::ERR_INVALID_AUTH_CREDENTIALS".to_owned());
        assert!(login.starts_with("127.0.0.1:8740 asks for an HTTP sign in"));
        let cert = explain(&url, "net::ERR_CERT_DATE_INVALID".to_owned());
        assert!(cert.contains("(net::ERR_CERT_DATE_INVALID)"));
        let other = explain(&url, "net::ERR_CONNECTION_REFUSED".to_owned());
        assert_eq!(other, "net::ERR_CONNECTION_REFUSED");
    }

    #[test]
    fn login_errors_are_told_apart() {
        assert!(is_login_error("net::ERR_INVALID_AUTH_CREDENTIALS"));
        assert!(is_login_error("ERR_PROXY_AUTH_REQUESTED"));
        assert!(!is_login_error("net::ERR_CERT_DATE_INVALID"));
    }

    #[test]
    fn certificate_errors_are_told_apart() {
        assert!(is_certificate_error("net::ERR_CERT_AUTHORITY_INVALID"));
        assert!(is_certificate_error("ERR_CERT_DATE_INVALID"));
        assert!(!is_certificate_error("net::ERR_CONNECTION_REFUSED"));
        let err = certificate_error("self-signed.badssl.com", "ERR_CERT_AUTHORITY_INVALID");
        assert!(err.ends_with("Call tandem.requestHuman"));
        assert!(!err.contains('\n'));
    }
}
