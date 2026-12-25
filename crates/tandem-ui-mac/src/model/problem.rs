//! What a tab shows when its page cannot: a failed load, a broken certificate, a
//! page whose process ended, or a page that stopped responding.
//!
//! The engine reports Chromium's numbers: a net error code for a failed load, or a
//! CEF termination status for an ended process. [`ProblemKind`] sorts them, and
//! [`PageProblem::new`] turns a kind into plain copy and the choices that make
//! sense, such as trying again or going back. The view that draws it lives in
//! `mac::problem`.

/// Something you can do about a problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemAction {
    /// Load the failed URL again.
    TryAgain,
    /// Go back to the page before.
    GoBack,
    /// Accept the broken certificate for this host until tandem quits, and load.
    VisitAnyway,
    /// End the page that stopped responding and load it fresh.
    Reload,
    /// Leave the page that stopped responding alone a while longer.
    Wait,
}

impl ProblemAction {
    /// The button label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::TryAgain => "Try again",
            Self::GoBack => "Go back",
            Self::VisitAnyway => "Visit anyway",
            Self::Reload => "Reload page",
            Self::Wait => "Wait",
        }
    }
}

/// Why a tab cannot show its page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemKind {
    /// No network, or the network changed under the load.
    Offline,
    /// The host name did not resolve.
    HostNotFound,
    /// Nothing accepted the connection.
    Refused,
    /// The site did not answer in time.
    TimedOut,
    /// The site closed the connection partway.
    ConnectionClosed,
    /// The site redirects in a loop.
    TooManyRedirects,
    /// A local file is missing.
    FileNotFound,
    /// A local file cannot be read.
    FileDenied,
    /// The site, or tandem, refuses to show the page here.
    Blocked,
    /// The site's TLS is too old or broken to talk to.
    Insecure,
    /// A broken certificate, with Chromium's net error code from -200 to -299.
    Certificate(i32),
    /// Any other failed load, with Chromium's net error code.
    LoadFailed(i32),
    /// The page's process crashed.
    Crashed,
    /// The page's process ran out of memory.
    OutOfMemory,
    /// Something outside tandem ended the page's process.
    Killed,
    /// Chromium could not start a process for the page.
    CouldNotStart,
    /// The page's process is alive but stopped responding.
    Unresponsive,
}

/// Net error codes tandem words on its own. Chromium's `net_error_list.h`.
pub mod net {
    #![allow(missing_docs)]
    pub const ABORTED: i32 = -3;
    pub const FILE_NOT_FOUND: i32 = -6;
    pub const TIMED_OUT: i32 = -7;
    pub const ACCESS_DENIED: i32 = -10;
    pub const BLOCKED_BY_CLIENT: i32 = -20;
    pub const NETWORK_CHANGED: i32 = -21;
    pub const BLOCKED_BY_ADMINISTRATOR: i32 = -22;
    pub const BLOCKED_BY_RESPONSE: i32 = -27;
    pub const CONNECTION_CLOSED: i32 = -100;
    pub const CONNECTION_RESET: i32 = -101;
    pub const CONNECTION_REFUSED: i32 = -102;
    pub const CONNECTION_ABORTED: i32 = -103;
    pub const NAME_NOT_RESOLVED: i32 = -105;
    pub const INTERNET_DISCONNECTED: i32 = -106;
    pub const SSL_PROTOCOL_ERROR: i32 = -107;
    pub const ADDRESS_UNREACHABLE: i32 = -109;
    pub const SSL_VERSION_OR_CIPHER_MISMATCH: i32 = -113;
    pub const CONNECTION_TIMED_OUT: i32 = -118;
    pub const NAME_RESOLUTION_FAILED: i32 = -137;
    pub const CERT_FIRST: i32 = -299;
    pub const CERT_LAST: i32 = -200;
    pub const CERT_COMMON_NAME_INVALID: i32 = -200;
    pub const CERT_DATE_INVALID: i32 = -201;
    pub const CERT_AUTHORITY_INVALID: i32 = -202;
    pub const TOO_MANY_REDIRECTS: i32 = -310;
    pub const UNSAFE_PORT: i32 = -312;
    pub const EMPTY_RESPONSE: i32 = -324;
    pub const DNS_TIMED_OUT: i32 = -803;
}

/// CEF's `cef_termination_status_t`, as the engine reports it for an ended page
/// process. `tandem-engine-cef` checks these against CEF's own values when it builds.
pub mod termination {
    /// Ended with a nonzero exit code that is no crash.
    pub const ABNORMAL: i32 = 0;
    /// Killed from outside, such as `kill` or Activity Monitor.
    pub const KILLED: i32 = 1;
    /// Crashed, such as a segfault.
    pub const CRASHED: i32 = 2;
    /// Ran out of memory.
    pub const OOM: i32 = 3;
    /// Failed to start.
    pub const LAUNCH_FAILED: i32 = 4;
    /// Failed a code integrity check.
    pub const INTEGRITY_FAILURE: i32 = 5;
}

/// True for Chromium's certificate errors.
#[must_use]
pub const fn is_certificate_error(code: i32) -> bool {
    code >= net::CERT_FIRST && code <= net::CERT_LAST
}

impl ProblemKind {
    /// The kind for a failed main frame load, or `None` when nothing failed that
    /// you need to see, such as a load another one replaced.
    #[must_use]
    pub const fn from_net_error(code: i32) -> Option<Self> {
        use net::*;
        if code == ABORTED || code >= 0 {
            return None;
        }
        Some(match code {
            INTERNET_DISCONNECTED | NETWORK_CHANGED | ADDRESS_UNREACHABLE => Self::Offline,
            NAME_NOT_RESOLVED | NAME_RESOLUTION_FAILED | DNS_TIMED_OUT => Self::HostNotFound,
            CONNECTION_REFUSED => Self::Refused,
            TIMED_OUT | CONNECTION_TIMED_OUT => Self::TimedOut,
            CONNECTION_CLOSED | CONNECTION_RESET | CONNECTION_ABORTED | EMPTY_RESPONSE => {
                Self::ConnectionClosed
            }
            TOO_MANY_REDIRECTS => Self::TooManyRedirects,
            FILE_NOT_FOUND => Self::FileNotFound,
            ACCESS_DENIED => Self::FileDenied,
            BLOCKED_BY_CLIENT | BLOCKED_BY_ADMINISTRATOR | BLOCKED_BY_RESPONSE | UNSAFE_PORT => {
                Self::Blocked
            }
            SSL_PROTOCOL_ERROR | SSL_VERSION_OR_CIPHER_MISMATCH => Self::Insecure,
            c if is_certificate_error(c) => Self::Certificate(c),
            c => Self::LoadFailed(c),
        })
    }

    /// The kind for a page process that ended, from its CEF termination status.
    /// A status CEF adds later reads as a crash.
    #[must_use]
    pub const fn from_termination_status(status: i32) -> Self {
        match status {
            termination::KILLED => Self::Killed,
            termination::OOM => Self::OutOfMemory,
            termination::LAUNCH_FAILED => Self::CouldNotStart,
            _ => Self::Crashed,
        }
    }

    /// True when the page's process ended, so the tab is blank until it loads again.
    #[must_use]
    pub const fn process_ended(self) -> bool {
        matches!(
            self,
            Self::Crashed | Self::OutOfMemory | Self::Killed | Self::CouldNotStart
        )
    }
}

/// What a tab shows in place of its page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageProblem {
    /// Why, for the shell to tell a hang from a failed load.
    pub kind: ProblemKind,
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

/// The host to name in copy, or "This site" when the URL has none.
fn host_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "This site".to_owned())
}

impl PageProblem {
    /// The problem for a failed main frame load, or `None` when nothing failed that
    /// you need to see, such as a load another one replaced.
    #[must_use]
    pub fn load_failed(url: &str, net_error: i32, can_go_back: bool) -> Option<Self> {
        ProblemKind::from_net_error(net_error).map(|kind| Self::new(kind, url, can_go_back))
    }

    /// The problem for a page process that ended with a CEF termination status.
    #[must_use]
    pub fn process_ended(url: &str, status: i32) -> Self {
        Self::new(ProblemKind::from_termination_status(status), url, false)
    }

    /// The same problem without Visit anyway, for an engine that cannot accept a broken
    /// certificate.
    #[must_use]
    pub fn without_visit_anyway(mut self) -> Self {
        self.secondary = self
            .secondary
            .filter(|action| *action != ProblemAction::VisitAnyway);
        self
    }

    /// The page's process crashed or ran out of memory.
    #[must_use]
    pub fn crashed(url: &str) -> Self {
        Self::new(ProblemKind::Crashed, url, false)
    }

    /// The page stopped responding.
    #[must_use]
    pub fn unresponsive(url: &str) -> Self {
        Self::new(ProblemKind::Unresponsive, url, false)
    }

    /// The page stopped responding, and `others` more tabs share its process, so
    /// reloading it reloads them too. The sheet says so.
    #[must_use]
    pub fn unresponsive_sharing(url: &str, others: usize) -> Self {
        let mut problem = Self::unresponsive(url);
        match others {
            0 => {}
            1 => problem
                .message
                .push_str(" 1 other tab of this site reloads with it."),
            n => problem
                .message
                .push_str(&format!(" {n} other tabs of this site reload with it.")),
        }
        problem
    }

    /// The copy and choices for `kind`. `can_go_back` offers Go back where it helps.
    #[must_use]
    pub fn new(kind: ProblemKind, url: &str, can_go_back: bool) -> Self {
        use ProblemKind as K;
        let host = host_of(url);
        let back = can_go_back.then_some(ProblemAction::GoBack);
        let safe_first = if can_go_back {
            ProblemAction::GoBack
        } else {
            ProblemAction::TryAgain
        };
        let (title, message, primary, secondary): (String, String, _, _) = match kind {
            K::Offline => (
                "You're offline".into(),
                "Check your Wi-Fi or network, then try again.".into(),
                ProblemAction::TryAgain,
                back,
            ),
            K::HostNotFound => (
                format!("Couldn't find {host}"),
                "Check the address for typos. If it's right, the site may be down.".into(),
                ProblemAction::TryAgain,
                back,
            ),
            K::Refused => (
                format!("{host} refused to connect"),
                "The site isn't accepting connections right now. If it runs on your Mac, check that it's started.".into(),
                ProblemAction::TryAgain,
                back,
            ),
            K::TimedOut => (
                format!("{host} took too long to answer"),
                "The site may be busy or your connection slow. Try again in a moment.".into(),
                ProblemAction::TryAgain,
                back,
            ),
            K::ConnectionClosed => (
                format!("{host} closed the connection"),
                "The site stopped answering partway. Try again in a moment.".into(),
                ProblemAction::TryAgain,
                back,
            ),
            K::TooManyRedirects => (
                format!("{host} keeps redirecting"),
                "The page sends you around in a loop. Clearing the site's cookies can fix it."
                    .into(),
                ProblemAction::TryAgain,
                back,
            ),
            K::FileNotFound => (
                "Couldn't find this file".into(),
                "It may have been moved, renamed or deleted.".into(),
                ProblemAction::TryAgain,
                back,
            ),
            K::FileDenied => (
                "Couldn't open this file".into(),
                "tandem doesn't have permission to read it.".into(),
                ProblemAction::TryAgain,
                back,
            ),
            K::Blocked => (
                "This page was blocked".into(),
                "The site doesn't allow it to be shown here.".into(),
                safe_first,
                None,
            ),
            K::Insecure => (
                format!("Couldn't connect securely to {host}"),
                "The site uses security tandem doesn't support. It may be out of date.".into(),
                ProblemAction::TryAgain,
                back,
            ),
            K::Certificate(code) => (
                format!("{host} may not be who it says"),
                certificate_message(code),
                safe_first,
                Some(ProblemAction::VisitAnyway),
            ),
            K::LoadFailed(_) => (
                "Couldn't load this page".into(),
                "Something went wrong between you and the site. Try again in a moment.".into(),
                ProblemAction::TryAgain,
                back,
            ),
            K::Crashed => (
                "This page stopped working".into(),
                "It may have run out of memory. Reloading usually brings it back.".into(),
                ProblemAction::TryAgain,
                None,
            ),
            K::OutOfMemory => (
                "This page ran out of memory".into(),
                "It needed more memory than it could have. Reloading starts it fresh. Closing other tabs can help.".into(),
                ProblemAction::TryAgain,
                None,
            ),
            K::Killed => (
                "This page was closed".into(),
                "Something outside tandem ended it, such as Activity Monitor. Reloading brings it back.".into(),
                ProblemAction::TryAgain,
                None,
            ),
            K::CouldNotStart => (
                "Couldn't open this page".into(),
                "tandem couldn't start it. Your Mac may be low on memory. Try again in a moment."
                    .into(),
                ProblemAction::TryAgain,
                None,
            ),
            K::Unresponsive => (
                "This page isn't responding".into(),
                "It may be busy or stuck. You can wait, or reload it and lose what it was doing."
                    .into(),
                ProblemAction::Reload,
                Some(ProblemAction::Wait),
            ),
        };
        Self {
            kind,
            title,
            message,
            url: url.to_owned(),
            primary,
            secondary,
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

/// Why a certificate is broken, then the risk. Going back is the safe choice.
fn certificate_message(code: i32) -> String {
    let why = match code {
        net::CERT_COMMON_NAME_INVALID => "Its security certificate is for a different site.",
        net::CERT_DATE_INVALID => "Its security certificate has expired or isn't valid yet.",
        net::CERT_AUTHORITY_INVALID => "Its security certificate isn't from a source macOS trusts.",
        _ => "Its security certificate doesn't check out.",
    };
    format!(
        "{why} Someone could be reading what you send. Only visit if you know why, such as a server on your own network."
    )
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
        assert!(!p.title.ends_with('.'), "{}", p.title);
        assert!(p.message.ends_with('.'), "{}", p.message);
        for action in p.actions() {
            let label = action.label();
            let rest: String = label.chars().skip(1).collect();
            assert_eq!(rest, rest.to_lowercase(), "{label}");
        }
    }

    #[test]
    fn aborted_and_success_show_nothing() {
        assert_eq!(PageProblem::load_failed(URL, net::ABORTED, true), None);
        assert_eq!(PageProblem::load_failed(URL, 0, true), None);
        assert_eq!(PageProblem::load_failed(URL, 1, true), None);
    }

    #[test]
    fn important_net_errors_map_to_their_kind() {
        use ProblemKind as K;
        for (code, kind) in [
            (-6, K::FileNotFound),
            (-7, K::TimedOut),
            (-10, K::FileDenied),
            (-20, K::Blocked),
            (-21, K::Offline),
            (-22, K::Blocked),
            (-27, K::Blocked),
            (-100, K::ConnectionClosed),
            (-101, K::ConnectionClosed),
            (-102, K::Refused),
            (-103, K::ConnectionClosed),
            (-105, K::HostNotFound),
            (-106, K::Offline),
            (-107, K::Insecure),
            (-109, K::Offline),
            (-113, K::Insecure),
            (-118, K::TimedOut),
            (-137, K::HostNotFound),
            (-200, K::Certificate(-200)),
            (-201, K::Certificate(-201)),
            (-202, K::Certificate(-202)),
            (-299, K::Certificate(-299)),
            (-300, K::LoadFailed(-300)),
            (-310, K::TooManyRedirects),
            (-312, K::Blocked),
            (-324, K::ConnectionClosed),
            (-803, K::HostNotFound),
            (-9999, K::LoadFailed(-9999)),
        ] {
            assert_eq!(ProblemKind::from_net_error(code), Some(kind), "{code}");
            let p = PageProblem::load_failed(URL, code, true).unwrap();
            assert_eq!(p.kind, kind);
            assert!(!kind.process_ended());
            copy_is_calm(&p);
        }
    }

    #[test]
    fn every_termination_status_maps_to_a_kind() {
        use ProblemKind as K;
        for (status, kind) in [
            (termination::ABNORMAL, K::Crashed),
            (termination::KILLED, K::Killed),
            (termination::CRASHED, K::Crashed),
            (termination::OOM, K::OutOfMemory),
            (termination::LAUNCH_FAILED, K::CouldNotStart),
            (termination::INTEGRITY_FAILURE, K::Crashed),
            (6, K::Crashed),
            (-1, K::Crashed),
        ] {
            assert_eq!(
                ProblemKind::from_termination_status(status),
                kind,
                "{status}"
            );
            let p = PageProblem::process_ended(URL, status);
            assert!(kind.process_ended());
            assert_eq!(p.actions(), [ProblemAction::TryAgain], "{status}");
            assert_eq!(p.url, URL);
            copy_is_calm(&p);
        }
    }

    #[test]
    fn ended_processes_explain_themselves() {
        let oom = PageProblem::process_ended(URL, termination::OOM);
        assert_eq!(oom.title, "This page ran out of memory");
        let killed = PageProblem::process_ended(URL, termination::KILLED);
        assert_eq!(killed.title, "This page was closed");
        let launch = PageProblem::process_ended(URL, termination::LAUNCH_FAILED);
        assert_eq!(launch.title, "Couldn't open this page");
        assert_eq!(PageProblem::crashed(URL).title, "This page stopped working");
    }

    #[test]
    fn offline_offers_retry_and_back() {
        let p = PageProblem::load_failed(URL, net::INTERNET_DISCONNECTED, true).unwrap();
        assert_eq!(p.title, "You're offline");
        assert_eq!(
            p.actions(),
            [ProblemAction::TryAgain, ProblemAction::GoBack]
        );
        assert_eq!(p.url, URL);
    }

    #[test]
    fn no_history_means_no_back() {
        let p = PageProblem::load_failed(URL, net::NAME_NOT_RESOLVED, false).unwrap();
        assert_eq!(p.title, "Couldn't find example.com");
        assert_eq!(p.actions(), [ProblemAction::TryAgain]);
    }

    #[test]
    fn blocked_pages_offer_one_way_out() {
        let back = PageProblem::load_failed(URL, net::BLOCKED_BY_CLIENT, true).unwrap();
        assert_eq!(back.actions(), [ProblemAction::GoBack]);
        let fresh = PageProblem::load_failed(URL, net::UNSAFE_PORT, false).unwrap();
        assert_eq!(fresh.actions(), [ProblemAction::TryAgain]);
    }

    #[test]
    fn certificates_put_safety_first() {
        assert!(is_certificate_error(-200));
        assert!(is_certificate_error(-299));
        assert!(!is_certificate_error(-300));
        assert!(!is_certificate_error(-199));
        let p = PageProblem::load_failed(URL, net::CERT_AUTHORITY_INVALID, true).unwrap();
        assert_eq!(p.primary, ProblemAction::GoBack);
        assert_eq!(p.secondary, Some(ProblemAction::VisitAnyway));
        assert!(p.message.contains("isn't from a source"));
        let fresh = PageProblem::load_failed(URL, net::CERT_DATE_INVALID, false).unwrap();
        assert_eq!(fresh.primary, ProblemAction::TryAgain);
        let name = PageProblem::load_failed(URL, net::CERT_COMMON_NAME_INVALID, false).unwrap();
        assert!(name.message.contains("different site"));
    }

    #[test]
    fn an_engine_that_cannot_accept_a_certificate_does_not_offer_to() {
        let page = |code| PageProblem::load_failed("https://a.com/", code, true).unwrap();
        let certificate = page(net::CERT_DATE_INVALID).without_visit_anyway();
        assert_eq!(certificate.primary, ProblemAction::GoBack);
        assert_eq!(certificate.secondary, None);
        let offline = page(net::INTERNET_DISCONNECTED);
        assert_eq!(offline.clone().without_visit_anyway(), offline);
    }

    #[test]
    fn unknown_errors_get_the_general_copy() {
        let p = PageProblem::load_failed(URL, -9999, true).unwrap();
        assert_eq!(p.title, "Couldn't load this page");
    }

    #[test]
    fn hostless_urls_name_this_site() {
        let p = PageProblem::load_failed("about:blank", net::CONNECTION_REFUSED, false).unwrap();
        assert_eq!(p.title, "This site refused to connect");
    }

    #[test]
    fn crash_offers_reload() {
        let p = PageProblem::crashed(URL);
        assert_eq!(p.actions(), [ProblemAction::TryAgain]);
        assert_eq!(ProblemAction::TryAgain.label(), "Try again");
    }

    #[test]
    fn a_hung_page_offers_reload_then_wait() {
        let p = PageProblem::unresponsive(URL);
        assert_eq!(p.kind, ProblemKind::Unresponsive);
        assert_eq!(p.title, "This page isn't responding");
        assert_eq!(p.actions(), [ProblemAction::Reload, ProblemAction::Wait]);
        assert!(!p.kind.process_ended());
        copy_is_calm(&p);
    }

    #[test]
    fn a_hung_page_names_the_tabs_that_reload_with_it() {
        let alone = PageProblem::unresponsive_sharing("https://a.test/", 0);
        assert_eq!(alone, PageProblem::unresponsive("https://a.test/"));
        let one = PageProblem::unresponsive_sharing("https://a.test/", 1);
        assert!(
            one.message
                .ends_with(" 1 other tab of this site reloads with it.")
        );
        let two = PageProblem::unresponsive_sharing("https://a.test/", 2);
        assert!(
            two.message
                .ends_with(" 2 other tabs of this site reload with it.")
        );
        assert_eq!(two.actions(), alone.actions());
    }
}
