//! What a tab shows when its page cannot: a failed load, a broken certificate or a
//! crashed page.
//!
//! The engine reports Chromium's net error code. This turns it into plain copy and
//! the choices that make sense, such as trying again or going back. The view that
//! draws it lives in `mac::problem`.

/// Something you can do about a problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemAction {
    /// Load the failed URL again.
    TryAgain,
    /// Go back to the page before.
    GoBack,
    /// Accept the broken certificate for this host until tandem quits, and load.
    VisitAnyway,
}

impl ProblemAction {
    /// The button label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::TryAgain => "Try again",
            Self::GoBack => "Go back",
            Self::VisitAnyway => "Visit anyway",
        }
    }
}

/// What a tab shows in place of its page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageProblem {
    /// One short line.
    pub title: String,
    /// What happened, then what you can do.
    pub message: String,
    /// The URL that failed, for Try again and Visit anyway.
    pub url: String,
    /// The filled button. Return picks it.
    pub primary: ProblemAction,
    /// The quieter button, if there is one.
    pub secondary: Option<ProblemAction>,
}

/// Net error codes tandem words on its own. Chromium's `net_error_list.h`.
mod code {
    pub(super) const ABORTED: i32 = -3;
    pub(super) const FILE_NOT_FOUND: i32 = -6;
    pub(super) const TIMED_OUT: i32 = -7;
    pub(super) const ACCESS_DENIED: i32 = -10;
    pub(super) const BLOCKED_BY_CLIENT: i32 = -20;
    pub(super) const NETWORK_CHANGED: i32 = -21;
    pub(super) const BLOCKED_BY_RESPONSE: i32 = -27;
    pub(super) const CONNECTION_CLOSED: i32 = -100;
    pub(super) const CONNECTION_RESET: i32 = -101;
    pub(super) const CONNECTION_REFUSED: i32 = -102;
    pub(super) const NAME_NOT_RESOLVED: i32 = -105;
    pub(super) const INTERNET_DISCONNECTED: i32 = -106;
    pub(super) const SSL_PROTOCOL_ERROR: i32 = -107;
    pub(super) const ADDRESS_UNREACHABLE: i32 = -109;
    pub(super) const SSL_VERSION_OR_CIPHER_MISMATCH: i32 = -113;
    pub(super) const CONNECTION_TIMED_OUT: i32 = -118;
    pub(super) const NAME_RESOLUTION_FAILED: i32 = -137;
    pub(super) const CERT_FIRST: i32 = -299;
    pub(super) const CERT_LAST: i32 = -200;
    pub(super) const CERT_DATE_INVALID: i32 = -201;
    pub(super) const CERT_AUTHORITY_INVALID: i32 = -202;
    pub(super) const TOO_MANY_REDIRECTS: i32 = -310;
    pub(super) const UNSAFE_PORT: i32 = -312;
    pub(super) const EMPTY_RESPONSE: i32 = -324;
    pub(super) const DNS_TIMED_OUT: i32 = -803;
}

/// The host to name in copy, or "This site" when the URL has none.
fn host_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "This site".to_owned())
}

/// True for Chromium's certificate errors.
#[must_use]
pub const fn is_certificate_error(code: i32) -> bool {
    code >= code::CERT_FIRST && code <= code::CERT_LAST
}

impl PageProblem {
    /// The problem for a failed main frame load, or `None` when nothing failed that
    /// you need to see, such as a load another one replaced.
    #[must_use]
    pub fn load_failed(url: &str, net_error: i32, can_go_back: bool) -> Option<Self> {
        if net_error == code::ABORTED || net_error >= 0 {
            return None;
        }
        let host = host_of(url);
        let back = can_go_back.then_some(ProblemAction::GoBack);
        let retry = |title: String, message: &str| Self {
            title,
            message: message.to_owned(),
            url: url.to_owned(),
            primary: ProblemAction::TryAgain,
            secondary: back,
        };
        let problem = match net_error {
            code::INTERNET_DISCONNECTED | code::NETWORK_CHANGED | code::ADDRESS_UNREACHABLE => {
                retry(
                    "You're offline".to_owned(),
                    "Check your Wi-Fi or network, then try again.",
                )
            }
            code::NAME_NOT_RESOLVED | code::NAME_RESOLUTION_FAILED | code::DNS_TIMED_OUT => retry(
                format!("Couldn't find {host}"),
                "Check the address for typos. If it's right, the site may be down.",
            ),
            code::CONNECTION_REFUSED => retry(
                format!("{host} refused to connect"),
                "The site isn't accepting connections right now. If it runs on your Mac, check that it's started.",
            ),
            code::TIMED_OUT | code::CONNECTION_TIMED_OUT => retry(
                format!("{host} took too long to answer"),
                "The site may be busy or your connection slow. Try again in a moment.",
            ),
            code::CONNECTION_CLOSED | code::CONNECTION_RESET | code::EMPTY_RESPONSE => retry(
                format!("{host} closed the connection"),
                "The site stopped answering partway. Try again in a moment.",
            ),
            code::TOO_MANY_REDIRECTS => retry(
                format!("{host} keeps redirecting"),
                "The page sends you around in a loop. Clearing the site's cookies can fix it.",
            ),
            code::FILE_NOT_FOUND => retry(
                "Couldn't find this file".to_owned(),
                "It may have been moved, renamed or deleted.",
            ),
            code::ACCESS_DENIED => retry(
                "Couldn't open this file".to_owned(),
                "tandem doesn't have permission to read it.",
            ),
            code::BLOCKED_BY_CLIENT | code::BLOCKED_BY_RESPONSE | code::UNSAFE_PORT => Self {
                secondary: None,
                primary: if can_go_back {
                    ProblemAction::GoBack
                } else {
                    ProblemAction::TryAgain
                },
                ..retry(
                    "This page was blocked".to_owned(),
                    "The site doesn't allow it to be shown here.",
                )
            },
            code::SSL_PROTOCOL_ERROR | code::SSL_VERSION_OR_CIPHER_MISMATCH => retry(
                format!("Couldn't connect securely to {host}"),
                "The site uses security tandem doesn't support. It may be out of date.",
            ),
            c if is_certificate_error(c) => Self::certificate(url, &host, c, can_go_back),
            _ => retry(
                "Couldn't load this page".to_owned(),
                "Something went wrong between you and the site. Try again in a moment.",
            ),
        };
        Some(problem)
    }

    /// A broken certificate. Going back is the safe choice, so it comes first.
    fn certificate(url: &str, host: &str, net_error: i32, can_go_back: bool) -> Self {
        let why = match net_error {
            code::CERT_DATE_INVALID => "Its security certificate has expired or isn't valid yet.",
            code::CERT_AUTHORITY_INVALID => {
                "Its security certificate isn't from a source macOS trusts."
            }
            _ => "Its security certificate doesn't check out.",
        };
        Self {
            title: format!("{host} may not be who it says"),
            message: format!(
                "{why} Someone could be reading what you send. Only visit if you know why, such as a server on your own network."
            ),
            url: url.to_owned(),
            primary: if can_go_back {
                ProblemAction::GoBack
            } else {
                ProblemAction::TryAgain
            },
            secondary: Some(ProblemAction::VisitAnyway),
        }
    }

    /// The page's process crashed or ran out of memory.
    #[must_use]
    pub fn crashed(url: &str) -> Self {
        Self {
            title: "This page stopped working".to_owned(),
            message: "It may have run out of memory. Reloading usually brings it back.".to_owned(),
            url: url.to_owned(),
            primary: ProblemAction::TryAgain,
            secondary: None,
        }
    }

    /// The choices in order, filled one first.
    #[must_use]
    pub fn actions(&self) -> Vec<ProblemAction> {
        std::iter::once(self.primary)
            .chain(self.secondary)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://example.com/a";

    fn copy_is_calm(p: &PageProblem) {
        for s in [&p.title, &p.message] {
            assert!(!s.contains('!'), "{s}");
            assert!(!s.contains('\u{2014}'), "{s}");
        }
        // Sentence case. A title may open with the site's host, which stays as typed.
        let opens_with_host = p.title.starts_with("example.com");
        assert!(
            opens_with_host || p.title.chars().next().is_some_and(char::is_uppercase),
            "{}",
            p.title
        );
    }

    #[test]
    fn aborted_and_success_show_nothing() {
        assert_eq!(PageProblem::load_failed(URL, code::ABORTED, true), None);
        assert_eq!(PageProblem::load_failed(URL, 0, true), None);
    }

    #[test]
    fn offline_offers_retry_and_back() {
        let p = PageProblem::load_failed(URL, code::INTERNET_DISCONNECTED, true).unwrap();
        assert_eq!(p.title, "You're offline");
        assert_eq!(
            p.actions(),
            [ProblemAction::TryAgain, ProblemAction::GoBack]
        );
        assert_eq!(p.url, URL);
        copy_is_calm(&p);
    }

    #[test]
    fn no_history_means_no_back() {
        let p = PageProblem::load_failed(URL, code::NAME_NOT_RESOLVED, false).unwrap();
        assert_eq!(p.title, "Couldn't find example.com");
        assert_eq!(p.actions(), [ProblemAction::TryAgain]);
    }

    #[test]
    fn certificates_put_safety_first() {
        assert!(is_certificate_error(-200));
        assert!(is_certificate_error(-299));
        assert!(!is_certificate_error(-300));
        let p = PageProblem::load_failed(URL, code::CERT_AUTHORITY_INVALID, true).unwrap();
        assert_eq!(p.primary, ProblemAction::GoBack);
        assert_eq!(p.secondary, Some(ProblemAction::VisitAnyway));
        assert!(p.message.contains("isn't from a source"));
        let fresh = PageProblem::load_failed(URL, code::CERT_DATE_INVALID, false).unwrap();
        assert_eq!(fresh.primary, ProblemAction::TryAgain);
        copy_is_calm(&fresh);
    }

    #[test]
    fn unknown_errors_get_the_general_copy() {
        let p = PageProblem::load_failed(URL, -9999, true).unwrap();
        assert_eq!(p.title, "Couldn't load this page");
        copy_is_calm(&p);
    }

    #[test]
    fn hostless_urls_name_this_site() {
        let p = PageProblem::load_failed("about:blank", code::CONNECTION_REFUSED, false).unwrap();
        assert_eq!(p.title, "This site refused to connect");
    }

    #[test]
    fn every_known_code_reads_calmly() {
        for c in [
            -6, -7, -10, -20, -21, -27, -100, -101, -102, -105, -106, -107, -109, -113, -118, -137,
            -201, -202, -250, -310, -312, -324, -803,
        ] {
            copy_is_calm(&PageProblem::load_failed(URL, c, true).unwrap());
        }
        copy_is_calm(&PageProblem::crashed(URL));
    }

    #[test]
    fn crash_offers_reload() {
        let p = PageProblem::crashed(URL);
        assert_eq!(p.actions(), [ProblemAction::TryAgain]);
        assert_eq!(ProblemAction::TryAgain.label(), "Try again");
    }
}
